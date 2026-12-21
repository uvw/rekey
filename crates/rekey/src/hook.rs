//! The hook thread: the keyboard hook, the mouse hook while Cmd is held, the engine, and
//! `SendInput`, which a helper thread makes for batches with mouse events. Nothing else runs
//! here, so the callbacks never wait behind slow work.

#![allow(unsafe_code)]

use crate::diag::{self, Event, ModeCause, ResetCause};
use crate::focus::Focus;
use crate::lang::Toggle;
use crate::log::log;
use crate::{crash, watchdog, win, worker};
use rekey_core::engine::{
    Context, Decision, Engine, KeyEvent, MARKER, Mode, MouseButton, Output, Source, Sources,
};
use rekey_core::rules::Chord;
use rekey_core::{Command, Groups, ModKeys, keys};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentThread, GetCurrentThreadId, INFINITE, SetEvent, SetThreadPriority,
    THREAD_PRIORITY_HIGHEST,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
    KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC_EX, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEINPUT, MapVirtualKeyExW, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, KillTimer, LLKHF_EXTENDED, LLKHF_INJECTED,
    LLKHF_LOWER_IL_INJECTED, LLMHF_INJECTED, LLMHF_LOWER_IL_INJECTED, MSG, MSLLHOOKSTRUCT,
    MsgWaitForMultipleObjectsEx, PM_NOREMOVE, PM_QS_SENDMESSAGE, PeekMessageW, PostThreadMessageW,
    QS_SENDMESSAGE, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_APP, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL,
    WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_TIMER, WM_XBUTTONDOWN,
};

/// Thread message: requests are waiting in the channel.
const WM_WAKE: u32 = WM_APP + 1;
/// Thread message: install (`wParam` 1) or remove (0) the mouse hook.
const WM_MOUSE_HOOK: u32 = WM_APP + 2;
/// Thread message: send the outputs the mouse hook held back.
const WM_FLUSH: u32 = WM_APP + 3;

/// `GetTickCount64` when the keyboard hook last saw any key. The hook watchdog compares it
/// with raw input.
pub static LAST_KEY_TICK: AtomicU64 = AtomicU64::new(0);

/// Work the daemon and the worker hand the hook thread.
#[derive(Debug)]
pub enum Request {
    Groups(Groups),
    Lang(Toggle),
    /// What Cmd+Space sends.
    CmdSpace(Chord),
    /// Whether keys and clicks from other programs get remapped like typed ones.
    RemapOtherPrograms(bool),
    Pause(bool),
    Focus(Focus),
    /// Keys may have changed without the hook seeing them: forget every held key.
    Reset(ResetCause),
    /// The hook stopped seeing keys: install it again.
    Reinstall,
    /// The worker thread's id, where commands go.
    Worker(u32),
    /// Diagnostics turned on or off.
    Diagnostics(bool),
    Quit,
}

/// A handle any thread can use to send the hook thread requests.
#[derive(Clone, Debug)]
pub struct HookSender {
    thread_id: u32,
    requests: Sender<Request>,
}

impl HookSender {
    pub fn send(&self, request: Request) {
        if self.requests.send(request).is_ok() {
            // SAFETY: posting to a thread that has ended fails harmlessly.
            unsafe { PostThreadMessageW(self.thread_id, WM_WAKE, 0, 0) };
        }
    }
}

#[derive(Debug)]
pub struct HookThread {
    sender: HookSender,
    handle: Option<JoinHandle<()>>,
}

impl HookThread {
    /// Starts the thread and waits until the keyboard hook is in.
    pub fn start(
        groups: Groups,
        sources: Sources,
        lang: Toggle,
        trace: bool,
    ) -> Result<Self, String> {
        let (requests, inbox) = channel();
        let (ready, started) = channel();
        let handle = std::thread::Builder::new()
            .name("hook".into())
            .spawn(move || run(groups, sources, lang, trace, &inbox, &ready))
            .map_err(|error| error.to_string())?;
        let thread_id = started.recv().map_err(|error| error.to_string())??;
        Ok(Self {
            sender: HookSender {
                thread_id,
                requests,
            },
            handle: Some(handle),
        })
    }

    pub fn sender(&self) -> HookSender {
        self.sender.clone()
    }

    pub fn send(&self, request: Request) {
        self.sender.send(request);
    }

    /// Releases what rekey injected, removes the hooks, and waits for the thread to end.
    pub fn stop(mut self) {
        self.send(Request::Quit);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Everything the hook callbacks need, owned by the hook thread.
struct State {
    engine: Engine,
    sources: Sources,
    focus: Focus,
    paused: bool,
    trace: bool,
    keyboard_hook: HHOOK,
    mouse_hook: HHOOK,
}

impl State {
    fn context(&self) -> Context {
        Context {
            mode: self.focus.mode(self.paused),
            app: self.focus.app,
        }
    }

    /// The outputs a mode change calls for, since the engine doesn't notice one on its own.
    /// Leaving Active returns Windows' modifiers to what's physically held. Leaving Elevated
    /// catches the engine up on keys typed there, which the hook never saw, and releases what
    /// Windows dropped on the way in. Also notes the change for diagnostics.
    fn on_mode_change(&mut self, before: Mode, cause: ModeCause) -> Vec<Output> {
        let after = self.context().mode;
        if after != before {
            diag::note(&Event::Mode {
                from: before,
                to: after,
                cause,
            });
        }
        // SAFETY: GetAsyncKeyState only reads key state.
        let held = |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
        mode_change(&mut self.engine, before, after, watchdog::physical, held)
    }
}

/// What the engine sends when the mode goes from `before` to `after`. `physical` reads what
/// raw input says the keyboards hold, and `held` whether Windows sees a key down.
fn mode_change(
    engine: &mut Engine,
    before: Mode,
    after: Mode,
    physical: impl FnOnce() -> (ModKeys, bool),
    held: impl Fn(u16) -> bool,
) -> Vec<Output> {
    if after == before {
        return Vec::new();
    }
    if before == Mode::Elevated {
        let (physical, caps) = physical();
        return engine.resync(physical, caps, held);
    }
    if before == Mode::Active && after == Mode::Elevated {
        return engine.enter_elevated();
    }
    if before == Mode::Active {
        return engine.release_injected();
    }
    Vec::new()
}

/// A key that arrived while outputs waited, sent again as it came: same scan code, same
/// extended flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Replay {
    pub vk: u16,
    pub scan: u16,
    pub extended: bool,
    pub down: bool,
}

/// One thing to send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Output(Output),
    Replay(Replay),
}

/// What the hook callback does with an event once outputs are queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Block,
    /// Block, and post `WM_FLUSH` because the queue was empty until now.
    BlockAndWake,
}

/// Outputs held back until the hook callback returns. A `SendInput` of mouse events inside
/// the mouse hook stalls on rekey's own busy hook until Windows times it out, so the mouse
/// hook queues instead. While anything waits here, or a batch with mouse events is still
/// going out, later key and button events queue behind it, so nothing reaches Windows out of
/// order.
#[derive(Debug, Default)]
pub struct Pending {
    items: Vec<Item>,
    /// A batch with mouse events is going out through [`MouseSender`].
    sending: bool,
    /// The keys in the batch going out.
    in_flight: Vec<u16>,
}

impl Pending {
    const fn new() -> Self {
        Self {
            items: Vec::new(),
            sending: false,
            in_flight: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && !self.sending
    }

    /// Whether a key event waiting here, or going out, lands after one for `vk` that passes
    /// now, so it decides whether Windows ends up holding `vk`.
    pub fn settles(&self, vk: u16) -> bool {
        self.in_flight.contains(&vk)
            || self.items.iter().any(|item| match *item {
                Item::Output(Output::Key { vk: queued, .. }) => queued == vk,
                Item::Replay(key) => key.vk == vk,
                Item::Output(_) => false,
            })
    }

    fn queue(&mut self, items: impl IntoIterator<Item = Item>) -> Verdict {
        let wake = self.items.is_empty();
        self.items.extend(items);
        if wake && !self.items.is_empty() {
            Verdict::BlockAndWake
        } else {
            Verdict::Block
        }
    }

    /// A mouse button event and the engine's decision on it.
    pub fn mouse(&mut self, decision: Decision, button: MouseButton, down: bool) -> Verdict {
        match decision {
            Decision::Swallow(outputs) => self.queue(outputs.into_iter().map(Item::Output)),
            Decision::Pass if self.is_empty() => Verdict::Pass,
            Decision::Pass => self.queue([Item::Output(Output::Mouse { button, down })]),
        }
    }

    /// A key event that arrived while outputs wait, and the engine's decision on it.
    pub fn key_behind(&mut self, decision: Decision, key: Replay) -> Verdict {
        match decision {
            Decision::Swallow(outputs) => self.queue(outputs.into_iter().map(Item::Output)),
            Decision::Pass => self.queue([Item::Replay(key)]),
        }
    }

    pub fn take(&mut self) -> Vec<Item> {
        std::mem::take(&mut self.items)
    }
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static PENDING: RefCell<Pending> = const { RefCell::new(Pending::new()) };
    static MOUSE_SENDER: RefCell<Option<MouseSender>> = const { RefCell::new(None) };
    static BATCH: RefCell<Vec<INPUT>> = const { RefCell::new(Vec::new()) };
    static WORKER: Cell<u32> = const { Cell::new(0) };
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|state| state.try_borrow_mut().ok()?.as_mut().map(f))
}

fn module() -> windows_sys::Win32::Foundation::HINSTANCE {
    // SAFETY: a null module name gives rekey's own module.
    unsafe { GetModuleHandleW(std::ptr::null()) }
}

fn install_keyboard_hook() -> HHOOK {
    // SAFETY: `keyboard_proc` has the signature a low-level hook needs.
    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module(), 0) }
}

fn run(
    groups: Groups,
    sources: Sources,
    lang: Toggle,
    trace: bool,
    inbox: &Receiver<Request>,
    ready: &Sender<Result<u32, String>>,
) {
    // SAFETY: MSG is plain data, and all zeros is a valid value.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: PeekMessageW creates this thread's message queue so thread messages can arrive.
    // The priority helps the callbacks answer within Windows' hook timeout under load.
    unsafe {
        PeekMessageW(
            &raw mut msg,
            std::ptr::null_mut(),
            WM_APP,
            WM_APP,
            PM_NOREMOVE,
        );
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            engine: Engine::new(groups, lang.hotkey()),
            sources,
            focus: Focus::default(),
            paused: false,
            trace,
            keyboard_hook: std::ptr::null_mut(),
            mouse_hook: std::ptr::null_mut(),
        });
    });
    let keyboard_hook = install_keyboard_hook();
    if keyboard_hook.is_null() {
        let _ = ready.send(Err(format!(
            "couldn't install the keyboard hook: code {}",
            win::last_error()
        )));
        STATE.with(|state| state.borrow_mut().take());
        return;
    }
    with_state(|state| state.keyboard_hook = keyboard_hook);
    // SAFETY: GetCurrentThreadId takes no arguments.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
    log!("hook installed");
    set_latency_timer(diag::enabled());

    // SAFETY: `msg` is a valid MSG for the loop to fill.
    while unsafe { GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        if msg.hwnd.is_null() && msg.message == WM_WAKE {
            if !handle_requests(inbox) {
                break;
            }
        } else if msg.hwnd.is_null() && msg.message == WM_FLUSH {
            send_in_order(Vec::new());
        } else if msg.hwnd.is_null() && msg.message == WM_MOUSE_HOOK {
            set_mouse_hook(msg.wParam != 0);
        } else if msg.hwnd.is_null() && msg.message == WM_TIMER && is_latency_timer(msg.wParam) {
            report_latency();
        } else {
            // SAFETY: `msg` came from GetMessageW.
            unsafe { DispatchMessageW(&raw const msg) };
        }
    }

    diag::note(&Event::Reset(ResetCause::Quit));
    let outputs = with_state(|state| state.engine.reset(state.context().mode)).unwrap_or_default();
    send_in_order(outputs);
    set_mouse_hook(false);
    // Keys typed while the last click went out wait in the queue, and no loop is left to
    // flush them.
    for _ in 0..8 {
        if PENDING.with(|pending| pending.borrow().items.is_empty()) {
            break;
        }
        send_in_order(Vec::new());
    }
    with_state(|state| {
        if !state.keyboard_hook.is_null() {
            // SAFETY: the hook was installed on this thread.
            unsafe { UnhookWindowsHookEx(state.keyboard_hook) };
        }
    });
    STATE.with(|state| state.borrow_mut().take());
    set_latency_timer(false);
    log!("hook removed");
}

/// Handles every waiting request. Returns false on `Quit`.
fn handle_requests(inbox: &Receiver<Request>) -> bool {
    while let Ok(request) = inbox.try_recv() {
        match request {
            Request::Groups(groups) => {
                with_state(|state| state.engine.set_groups(groups));
            }
            Request::Lang(toggle) => {
                with_state(|state| state.engine.set_lang_hotkey(toggle.hotkey()));
            }
            Request::CmdSpace(chord) => {
                with_state(|state| state.engine.set_cmd_space(chord));
            }
            Request::RemapOtherPrograms(on) => {
                with_state(|state| state.sources.remap_other_programs = on);
            }
            Request::Pause(paused) => {
                let outputs = with_state(|state| {
                    let before = state.context().mode;
                    state.paused = paused;
                    let cause = if paused {
                        ModeCause::Pause
                    } else {
                        ModeCause::Resume
                    };
                    state.on_mode_change(before, cause)
                });
                send_in_order(outputs.unwrap_or_default());
            }
            Request::Focus(focus) => {
                let outputs = with_state(|state| {
                    let before = state.context().mode;
                    state.focus = focus;
                    state.on_mode_change(before, ModeCause::Focus)
                });
                send_in_order(outputs.unwrap_or_default());
            }
            Request::Reset(cause) => {
                diag::note(&Event::Reset(cause));
                watchdog::forget_physical();
                let outputs = with_state(|state| state.engine.reset(state.context().mode))
                    .unwrap_or_default();
                send_in_order(outputs);
            }
            Request::Reinstall => reinstall(),
            Request::Worker(thread_id) => WORKER.with(|worker| worker.set(thread_id)),
            Request::Diagnostics(on) => set_latency_timer(on),
            Request::Quit => return false,
        }
    }
    true
}

/// Removes and installs the hooks again after Windows dropped them, and starts the engine
/// clean, since it missed every key in between.
fn reinstall() {
    diag::note(&Event::Reset(ResetCause::Reinstall));
    let outputs = with_state(|state| state.engine.reset(state.context().mode)).unwrap_or_default();
    send_in_order(outputs);
    set_mouse_hook(false);
    with_state(|state| {
        if !state.keyboard_hook.is_null() {
            // SAFETY: the hook was installed on this thread; removing a dropped hook fails
            // harmlessly.
            unsafe { UnhookWindowsHookEx(state.keyboard_hook) };
        }
        state.keyboard_hook = install_keyboard_hook();
        if state.keyboard_hook.is_null() {
            log!(
                "error: couldn't install the keyboard hook again: code {}",
                win::last_error()
            );
        } else {
            log!("hook installed again");
        }
    });
}

fn set_mouse_hook(on: bool) {
    with_state(|state| {
        if on && state.mouse_hook.is_null() {
            // SAFETY: `mouse_proc` has the signature a low-level hook needs.
            state.mouse_hook =
                unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module(), 0) };
            if state.mouse_hook.is_null() {
                log!(
                    "error: couldn't install the mouse hook: code {}",
                    win::last_error()
                );
            }
        } else if !on && !state.mouse_hook.is_null() {
            // SAFETY: the hook was installed by this thread.
            unsafe { UnhookWindowsHookEx(state.mouse_hook) };
            state.mouse_hook = std::ptr::null_mut();
        }
    });
}

/// Codes for posting a command as a thread message without allocating.
pub fn command_code(command: Command) -> usize {
    match command {
        Command::Lock => 1,
        Command::Minimize => 2,
        Command::NextAppWindow => 3,
        Command::SwitchLanguage => 4,
        Command::MouseHook(false) => 5,
        Command::MouseHook(true) => 6,
    }
}

pub fn command_from(code: usize) -> Option<Command> {
    Some(match code {
        1 => Command::Lock,
        2 => Command::Minimize,
        3 => Command::NextAppWindow,
        4 => Command::SwitchLanguage,
        5 => Command::MouseHook(false),
        6 => Command::MouseHook(true),
        _ => return None,
    })
}

/// The keyboard layout of the program in focus, which decides the scan code for a key code.
fn foreground_layout() -> HKL {
    // SAFETY: plain queries on the foreground window's thread.
    unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
        GetKeyboardLayout(thread)
    }
}

fn key_input(vk: u16, scan: u16, extended: bool, down: bool) -> INPUT {
    let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    crash::note(vk, down);
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: MARKER,
            },
        },
    }
}

fn mapped_key_input(vk: u16, down: bool, layout: HKL) -> INPUT {
    // SAFETY: MapVirtualKeyExW only reads the keyboard layout.
    let scan = unsafe { MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC_EX, layout) };
    #[allow(clippy::cast_possible_truncation)]
    key_input(vk, (scan & 0xFF) as u16, keys::is_extended(vk), down)
}

fn mouse_input(button: MouseButton, down: bool) -> INPUT {
    let flags = match (button, down) {
        (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
        (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
        (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
        (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
        (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
        (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
    };
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: MARKER,
            },
        },
    }
}

fn send_input(batch: &[INPUT]) -> u32 {
    let count = u32::try_from(batch.len()).unwrap_or(0);
    // SAFETY: the pointer and count describe `batch`, and the size is one INPUT's.
    unsafe {
        SendInput(
            count,
            batch.as_ptr(),
            i32::try_from(size_of::<INPUT>()).unwrap_or(0),
        )
    }
}

fn has_mouse(batch: &[INPUT]) -> bool {
    batch.iter().any(|input| input.r#type == INPUT_MOUSE)
}

/// An event handle the hook thread and the mouse sender share.
#[derive(Debug)]
struct EventHandle(HANDLE);

// SAFETY: an event handle can be used and closed from any thread.
unsafe impl Send for EventHandle {}
// SAFETY: as above; `SetEvent` and waits are thread-safe.
unsafe impl Sync for EventHandle {}

impl Drop for EventHandle {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateEventW and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// A thread that sends the batches holding mouse events. `SendInput` of a mouse event can
/// wait for the low-level mouse hooks, Rekey's own included, and the hook thread can't
/// answer its own hook while it's inside that call. Now and then the call waited out
/// Windows' hook timeout and the click never arrived. So the hook thread hands the batch
/// over and keeps answering its hooks until the batch is out.
#[derive(Debug)]
struct MouseSender {
    /// Each batch goes with a number, which its report carries back.
    batches: Sender<(u64, Vec<INPUT>)>,
    sent: Receiver<(u64, u32)>,
    done: Arc<EventHandle>,
    last: Cell<u64>,
}

/// What [`report_for`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Report {
    Sent(u32),
    NotYet,
    Gone,
}

/// Waits up to `wait` for the report on batch `id`. Drops late reports on earlier batches,
/// which a timed-out wait left behind.
fn report_for(sent: &Receiver<(u64, u32)>, id: u64, wait: Duration) -> Report {
    let deadline = Instant::now() + wait;
    loop {
        match sent.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok((got, count)) if got == id => return Report::Sent(count),
            Ok(_) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return Report::NotYet,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Report::Gone,
        }
    }
}

impl MouseSender {
    fn start() -> Result<Self, String> {
        // SAFETY: an unnamed auto-reset event, not signaled.
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(format!(
                "couldn't create an event: code {}",
                win::last_error()
            ));
        }
        let done = Arc::new(EventHandle(event));
        let (batches, inbox) = channel::<(u64, Vec<INPUT>)>();
        let (report, sent) = channel();
        let signal = Arc::clone(&done);
        std::thread::Builder::new()
            .name("mouse sender".into())
            .spawn(move || {
                for (id, batch) in inbox {
                    let _ = report.send((id, send_input(&batch)));
                    // SAFETY: the event lives as long as `signal`.
                    unsafe { SetEvent(signal.0) };
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            batches,
            sent,
            done,
            last: Cell::new(0),
        })
    }

    /// Sends `batch` from the sender thread and waits for it, answering this thread's hooks
    /// meanwhile. Returns how many events went out, or `None` when the sender is gone.
    fn send(&self, batch: Vec<INPUT>) -> Option<u32> {
        let id = self.last.get() + 1;
        self.last.set(id);
        self.batches.send((id, batch)).ok()?;
        loop {
            // SAFETY: one valid handle; QS_SENDMESSAGE wakes for the hook calls Windows sends.
            let woke = unsafe {
                MsgWaitForMultipleObjectsEx(1, &raw const self.done.0, INFINITE, QS_SENDMESSAGE, 0)
            };
            if woke == WAIT_OBJECT_0 {
                // The event may be left over from a batch whose wait timed out.
                match report_for(&self.sent, id, Duration::ZERO) {
                    Report::Sent(count) => return Some(count),
                    Report::Gone => return None,
                    Report::NotYet => continue,
                }
            }
            if woke != WAIT_OBJECT_0 + 1 {
                log!(
                    "error: waiting for the mouse sender failed: code {}",
                    win::last_error()
                );
                return self.poll(id);
            }
            answer_hooks();
        }
    }

    /// Waits for batch `id` without the event, answering the hooks every few milliseconds.
    /// The batch may still be inside `SendInput`, and keys queued behind it must stay queued
    /// until it's out, so this waits for as long as the sender thread lives.
    fn poll(&self, id: u64) -> Option<u32> {
        loop {
            answer_hooks();
            match report_for(&self.sent, id, Duration::from_millis(5)) {
                Report::Sent(count) => return Some(count),
                Report::Gone => return None,
                Report::NotYet => {}
            }
        }
    }
}

/// Handles the messages sent to this thread, the hook calls among them, and leaves posted
/// messages for the loop in `run`.
fn answer_hooks() {
    // SAFETY: MSG is plain data, and all zeros is a valid value.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: PM_QS_SENDMESSAGE handles only sent messages, and PM_NOREMOVE leaves the rest.
    unsafe {
        PeekMessageW(
            &raw mut msg,
            std::ptr::null_mut(),
            0,
            0,
            PM_NOREMOVE | PM_QS_SENDMESSAGE,
        );
    }
}

/// Sends a batch with mouse events through [`MouseSender`], with later events queued behind
/// it until it's out.
fn send_mouse_batch(batch: Vec<INPUT>) -> u32 {
    let ready = MOUSE_SENDER.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.is_none() {
            match MouseSender::start() {
                Ok(sender) => *cell = Some(sender),
                Err(error) => log!("error: couldn't start the mouse sender: {error}"),
            }
        }
        cell.is_some()
    });
    if !ready {
        return send_input(&batch);
    }
    let keys = batch
        .iter()
        .filter(|input| input.r#type == INPUT_KEYBOARD)
        // SAFETY: a keyboard INPUT holds its `ki` member.
        .map(|input| unsafe { input.Anonymous.ki.wVk })
        .collect();
    PENDING.with(|pending| {
        let mut pending = pending.borrow_mut();
        pending.sending = true;
        pending.in_flight = keys;
    });
    // The hook calls answered while waiting only queue, so nothing here borrows the sender
    // mutably.
    let sent =
        MOUSE_SENDER.with(|cell| cell.borrow().as_ref().and_then(|sender| sender.send(batch)));
    PENDING.with(|pending| {
        let mut pending = pending.borrow_mut();
        pending.sending = false;
        pending.in_flight.clear();
    });
    sent.unwrap_or(0)
}

fn flush(batch: &mut Vec<INPUT>) {
    if batch.is_empty() {
        return;
    }
    let count = u32::try_from(batch.len()).unwrap_or(0);
    let sent = if has_mouse(batch) {
        send_mouse_batch(std::mem::take(batch))
    } else {
        send_input(batch)
    };
    if sent != count {
        log!(
            "error: SendInput sent {sent} of {count} events: code {}",
            win::last_error()
        );
    }
    batch.clear();
}

fn post_command(command: Command) {
    // SAFETY: posting thread messages; a thread that has ended makes the post fail.
    unsafe {
        match command {
            Command::MouseHook(on) => {
                PostThreadMessageW(GetCurrentThreadId(), WM_MOUSE_HOOK, usize::from(on), 0);
            }
            other => {
                let worker = WORKER.with(Cell::get);
                if worker == 0
                    || PostThreadMessageW(worker, worker::WM_RUN_COMMAND, command_code(other), 0)
                        == 0
                {
                    log!("error: couldn't hand {other:?} to the worker thread");
                }
            }
        }
    }
}

/// Sends key and mouse items in one `SendInput` per run, and posts commands to run after
/// the hook callback returns.
fn send_items(items: impl IntoIterator<Item = Item>) {
    let mut items = items.into_iter().peekable();
    if items.peek().is_none() {
        return;
    }
    BATCH.with(|batch| {
        let Ok(mut batch) = batch.try_borrow_mut() else {
            log!(
                "error: dropped {} outputs because sending was already under way",
                items.count()
            );
            return;
        };
        let mut layout = None;
        for item in items {
            match item {
                Item::Output(Output::Key { vk, down }) => {
                    let layout = *layout.get_or_insert_with(foreground_layout);
                    batch.push(mapped_key_input(vk, down, layout));
                }
                Item::Output(Output::Mouse { button, down }) => {
                    batch.push(mouse_input(button, down));
                }
                Item::Output(Output::Command(command)) => {
                    flush(&mut batch);
                    post_command(command);
                }
                Item::Replay(key) => {
                    batch.push(key_input(key.vk, key.scan, key.extended, key.down));
                }
            }
        }
        flush(&mut batch);
    });
}

fn send_outputs(outputs: Vec<Output>) {
    send_items(outputs.into_iter().map(Item::Output));
}

/// Sends whatever the mouse hook held back, then `outputs`. For use outside hook callbacks.
fn send_in_order(outputs: Vec<Output>) {
    let mut all = PENDING.with(|pending| pending.borrow_mut().take());
    all.extend(outputs.into_iter().map(Item::Output));
    send_items(all);
}

/// Applies a verdict in a hook callback: blocks the event, and wakes the hook thread to send
/// the queue after the callback returns.
fn blocked(verdict: Verdict) -> bool {
    if verdict == Verdict::BlockAndWake {
        // SAFETY: posting a thread message to the current thread.
        unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_FLUSH, 0, 0) };
    }
    verdict != Verdict::Pass
}

/// The engine's decision, or `Pass` with a log line when the state is out of reach.
fn decide(event: &str, f: impl FnOnce(&mut State) -> Decision) -> Decision {
    with_state(f).unwrap_or_else(|| {
        log!("error: hook state busy; passing a {event} event through");
        Decision::Pass
    })
}

/// Hook callbacks timed since the last latency line, and the slowest in microseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Latency {
    pub events: u64,
    pub slowest_us: u64,
}

impl Latency {
    pub fn add(&mut self, micros: u64) {
        self.events += 1;
        self.slowest_us = self.slowest_us.max(micros);
    }
}

/// How often diagnostics sum up hook latency.
const LATENCY_PERIOD_MS: u32 = 60_000;

thread_local! {
    static LATENCY: Cell<Latency> = const { Cell::new(Latency { events: 0, slowest_us: 0 }) };
    /// The latency timer's ID, or 0 while it's off.
    static LATENCY_TIMER: Cell<usize> = const { Cell::new(0) };
}

/// Runs the latency timer only while diagnostics are on, so the hook thread sleeps otherwise.
fn set_latency_timer(on: bool) {
    LATENCY_TIMER.with(|timer| {
        if on && timer.get() == 0 {
            // SAFETY: a thread timer; with no window its WM_TIMER comes to this thread's queue.
            timer.set(unsafe { SetTimer(std::ptr::null_mut(), 0, LATENCY_PERIOD_MS, None) });
        } else if !on && timer.get() != 0 {
            // SAFETY: the timer was set on this thread.
            unsafe { KillTimer(std::ptr::null_mut(), timer.get()) };
            timer.set(0);
            LATENCY.with(|cell| cell.set(Latency::default()));
        }
    });
}

fn is_latency_timer(id: usize) -> bool {
    id != 0 && id == LATENCY_TIMER.with(Cell::get)
}

fn report_latency() {
    let latency = LATENCY.with(|cell| cell.replace(Latency::default()));
    if latency.events > 0 {
        diag::note(&Event::Latency {
            events: latency.events,
            slowest_us: latency.slowest_us,
        });
    }
}

/// Runs a hook callback, timing it when diagnostics are on.
fn timed(callback: impl FnOnce() -> LRESULT) -> LRESULT {
    if !diag::enabled() {
        return callback();
    }
    let start = Instant::now();
    let result = callback();
    let micros = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
    LATENCY.with(|cell| {
        let mut latency = cell.get();
        latency.add(micros);
        cell.set(latency);
    });
    result
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows passes the hook's arguments through unchanged.
    timed(|| unsafe { keyboard_event(code, wparam, lparam) })
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows passes the hook's arguments through unchanged.
    timed(|| unsafe { mouse_event(code, wparam, lparam) })
}

unsafe fn keyboard_event(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION.cast_signed() {
        // SAFETY: GetTickCount64 takes no arguments.
        LAST_KEY_TICK.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
        // SAFETY: for HC_ACTION, `lparam` points to the event's KBDLLHOOKSTRUCT.
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        #[allow(clippy::cast_possible_truncation)]
        let event = KeyEvent {
            vk: info.vkCode as u16,
            scan: info.scanCode as u16,
            down: matches!(
                u32::try_from(wparam).unwrap_or(0),
                WM_KEYDOWN | WM_SYSKEYDOWN
            ),
        };
        let injected = info.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED) != 0;
        // Another program's key passes at once, even ahead of outputs queued behind a click:
        // sending it again later would replace the program's own `dwExtraInfo` with Rekey's.
        let source = if info.dwExtraInfo == MARKER {
            Source::Rekey
        } else {
            with_state(|state| {
                let source = state.sources.of(injected, info.dwExtraInfo);
                if source == Source::OtherProgram {
                    // A key Rekey queued for the same key lands after this one and decides what
                    // Windows holds, as the engine already expects.
                    let settled = PENDING.with(|pending| {
                        pending
                            .try_borrow()
                            .is_ok_and(|pending| pending.settles(event.vk))
                    });
                    if settled {
                        if event.down {
                            state.engine.on_other_input();
                        }
                    } else {
                        state.engine.on_other_program_key(event);
                    }
                    if state.trace {
                        log!("key {event:?} from another program -> Pass");
                    }
                }
                source
            })
            .unwrap_or(Source::Typed)
        };
        if source == Source::Typed {
            let decision = decide("key", |state| {
                let decision = state.engine.on_key(event, &state.context());
                if state.trace {
                    log!("key {event:?} -> {decision:?}");
                }
                decision
            });
            let queued = PENDING.with(|pending| {
                let mut pending = pending.borrow_mut();
                if pending.is_empty() {
                    Err(decision)
                } else {
                    let key = Replay {
                        vk: event.vk,
                        scan: event.scan,
                        extended: info.flags & LLKHF_EXTENDED != 0,
                        down: event.down,
                    };
                    Ok(pending.key_behind(decision, key))
                }
            });
            match queued {
                Ok(verdict) => {
                    if blocked(verdict) {
                        return 1;
                    }
                }
                // Keys go out from inside the callback. Queuing them would turn any physical
                // key that arrives before the flush into an injected copy.
                Err(Decision::Swallow(outputs)) => {
                    send_outputs(outputs);
                    return 1;
                }
                Err(Decision::Pass) => {}
            }
        }
    }
    // SAFETY: passes the event on unchanged.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

unsafe fn mouse_event(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION.cast_signed() {
        // SAFETY: for HC_ACTION, `lparam` points to the event's MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        let message = u32::try_from(wparam).unwrap_or(0);
        let button = match message {
            WM_LBUTTONDOWN | WM_LBUTTONUP => Some(MouseButton::Left),
            WM_RBUTTONDOWN | WM_RBUTTONUP => Some(MouseButton::Right),
            WM_MBUTTONDOWN | WM_MBUTTONUP => Some(MouseButton::Middle),
            _ => None,
        };
        let down = matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN);
        if button.is_none()
            && matches!(message, WM_XBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL)
            && info.dwExtraInfo != MARKER
        {
            with_state(|state| state.engine.on_other_input());
        }
        if let Some(button) = button {
            let injected = info.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED) != 0;
            let source = if info.dwExtraInfo == MARKER {
                Source::Rekey
            } else {
                with_state(|state| state.sources.of(injected, info.dwExtraInfo))
                    .unwrap_or(Source::Typed)
            };
            if source == Source::OtherProgram && down {
                with_state(|state| state.engine.on_other_input());
            }
            if source != Source::Typed && with_state(|state| state.trace).unwrap_or(false) {
                let from = if source == Source::Rekey {
                    ", sent by Rekey"
                } else {
                    " from another program"
                };
                log!("mouse {button:?} down: {down}{from} -> Pass");
            }
            if source == Source::Typed {
                let decision = decide("mouse button", |state| {
                    let decision = state.engine.on_mouse_button(button, down);
                    if state.trace {
                        log!("mouse {button:?} down: {down} -> {decision:?}");
                    }
                    decision
                });
                let verdict =
                    PENDING.with(|pending| pending.borrow_mut().mouse(decision, button, down));
                if blocked(verdict) {
                    return 1;
                }
            }
        }
    }
    // SAFETY: passes the event on unchanged.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(vk: u16, down: bool) -> Item {
        Item::Output(Output::Key { vk, down })
    }

    fn click(down: bool) -> Item {
        Item::Output(Output::Mouse {
            button: MouseButton::Left,
            down,
        })
    }

    fn replay(vk: u16, scan: u16, extended: bool) -> Replay {
        Replay {
            vk,
            scan,
            extended,
            down: true,
        }
    }

    fn swallow(items: &[Item]) -> Decision {
        Decision::Swallow(
            items
                .iter()
                .map(|item| match item {
                    Item::Output(output) => *output,
                    Item::Replay(_) => unreachable!(),
                })
                .collect(),
        )
    }

    #[test]
    fn a_swallowed_click_queues_and_wakes_once() {
        let mut pending = Pending::default();
        assert_eq!(
            pending.mouse(
                swallow(&[key(0xA2, true), click(true)]),
                MouseButton::Left,
                true
            ),
            Verdict::BlockAndWake
        );
        assert_eq!(
            pending.mouse(Decision::Pass, MouseButton::Left, false),
            Verdict::Block
        );
        assert_eq!(pending.take(), [key(0xA2, true), click(true), click(false)]);
        assert!(pending.is_empty());
    }

    #[test]
    fn buttons_pass_when_nothing_waits() {
        let mut pending = Pending::default();
        assert_eq!(
            pending.mouse(Decision::Pass, MouseButton::Right, true),
            Verdict::Pass
        );
        assert!(pending.is_empty());
    }

    #[test]
    fn keys_queue_behind_a_held_back_click_as_they_came() {
        let mut pending = Pending::default();
        pending.mouse(swallow(&[click(true)]), MouseButton::Left, true);
        let numpad_enter = replay(keys::RETURN, 0x1C, true);
        assert_eq!(
            pending.key_behind(Decision::Pass, numpad_enter),
            Verdict::Block
        );
        assert_eq!(
            pending.key_behind(swallow(&[key(0xA2, false)]), replay(0x5B, 0x5B, true)),
            Verdict::Block
        );
        assert_eq!(
            pending.take(),
            [click(true), Item::Replay(numpad_enter), key(0xA2, false)]
        );
    }

    #[test]
    fn an_empty_swallow_neither_blocks_twice_nor_wakes() {
        let mut pending = Pending::default();
        assert_eq!(
            pending.mouse(Decision::Swallow(Vec::new()), MouseButton::Left, true),
            Verdict::Block
        );
        assert!(pending.is_empty());
    }

    #[test]
    fn events_queue_while_a_mouse_batch_goes_out() {
        let mut pending = Pending {
            sending: true,
            ..Pending::default()
        };
        assert!(!pending.is_empty(), "a batch going out counts as waiting");
        assert_eq!(
            pending.mouse(Decision::Pass, MouseButton::Left, false),
            Verdict::BlockAndWake,
            "a passed button waits its turn and wakes the flush once"
        );
        let a = replay(keys::letter('A'), 0x1E, false);
        assert_eq!(pending.key_behind(Decision::Pass, a), Verdict::Block);
        assert_eq!(pending.take(), [click(false), Item::Replay(a)]);
        pending.sending = false;
        assert!(pending.is_empty());
        assert_eq!(
            pending.mouse(Decision::Pass, MouseButton::Left, true),
            Verdict::Pass
        );
    }

    #[test]
    fn only_batches_with_mouse_events_go_through_the_sender() {
        let keys = [key_input(0xA2, 0x1D, false, true)];
        assert!(!has_mouse(&keys));
        let mixed = [keys[0], mouse_input(MouseButton::Left, true)];
        assert!(has_mouse(&mixed));
    }

    #[test]
    fn the_mouse_sender_answers_each_batch() {
        let sender = MouseSender::start().unwrap();
        // An empty batch injects nothing; SendInput only reports that it sent none.
        for _ in 0..3 {
            assert_eq!(sender.send(Vec::new()), Some(0));
        }
    }

    #[test]
    fn the_mouse_sender_waits_for_its_batch_when_the_wait_fails() {
        let (batches, _inbox) = channel();
        let (report, sent) = channel();
        // A null handle fails MsgWaitForMultipleObjectsEx at once.
        let sender = MouseSender {
            batches,
            sent,
            done: Arc::new(EventHandle(std::ptr::null_mut())),
            last: Cell::new(0),
        };
        let slow = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            report.send((1, 7)).unwrap();
        });
        assert_eq!(
            sender.send(Vec::new()),
            Some(7),
            "still in SendInput after 1 s"
        );
        slow.join().unwrap();
    }

    #[test]
    fn a_queued_key_settles_what_windows_holds() {
        let mut pending = Pending::default();
        pending.mouse(
            swallow(&[key(0xA2, true), click(true)]),
            MouseButton::Left,
            true,
        );
        assert!(pending.settles(0xA2), "the queued left Ctrl lands last");
        assert!(!pending.settles(0xA0));
        pending.take();
        pending.sending = true;
        pending.in_flight = vec![0xA0];
        assert!(pending.settles(0xA0), "the batch going out lands last");
        pending.key_behind(Decision::Pass, replay(keys::RETURN, 0x1C, false));
        assert!(pending.settles(keys::RETURN));
    }

    #[test]
    fn a_late_report_is_dropped() {
        let (report, sent) = channel();
        report.send((1, 3)).unwrap();
        assert_eq!(report_for(&sent, 2, Duration::ZERO), Report::NotYet);
        report.send((2, 5)).unwrap();
        assert_eq!(report_for(&sent, 2, Duration::ZERO), Report::Sent(5));
        report.send((3, 1)).unwrap();
        report.send((4, 2)).unwrap();
        assert_eq!(
            report_for(&sent, 4, Duration::from_millis(10)),
            Report::Sent(2)
        );
        drop(report);
        assert_eq!(report_for(&sent, 5, Duration::ZERO), Report::Gone);
    }

    fn engine() -> Engine {
        Engine::new(Groups::default(), rekey_core::LangHotkey::CtrlShift)
    }

    fn press(engine: &mut Engine, vk: u16, down: bool) -> Decision {
        let event = KeyEvent { vk, scan: 0, down };
        engine.on_key(event, &Context::default())
    }

    #[test]
    fn leaving_an_elevated_window_resyncs_the_engine() {
        let mut engine = engine();
        press(&mut engine, keys::LWIN, true);
        press(&mut engine, keys::letter('C'), true);
        press(&mut engine, keys::letter('C'), false);
        let off = Output::Key {
            vk: keys::LCONTROL,
            down: false,
        };
        let entering = mode_change(
            &mut engine,
            Mode::Active,
            Mode::Elevated,
            || unreachable!("raw input is read only on the way out"),
            |_| unreachable!(),
        );
        assert_eq!(entering, [off]);
        // Cmd came up in the elevated window, and Windows kept the left Ctrl it dropped.
        let leaving = mode_change(
            &mut engine,
            Mode::Elevated,
            Mode::Active,
            || (ModKeys::NONE, false),
            |vk| vk == keys::LCONTROL,
        );
        assert_eq!(leaving, [off, Output::Command(Command::MouseHook(false))]);
        assert!(!engine.cmd_held());
        assert_eq!(
            mode_change(
                &mut engine,
                Mode::Active,
                Mode::Active,
                || unreachable!(),
                |_| false
            ),
            []
        );
    }

    #[test]
    fn leaving_a_pause_changes_nothing() {
        let mut engine = engine();
        assert_eq!(
            mode_change(
                &mut engine,
                Mode::Off,
                Mode::Active,
                || unreachable!(),
                |_| false
            ),
            []
        );
    }

    #[test]
    fn latency_keeps_the_count_and_the_slowest() {
        let mut latency = Latency::default();
        for micros in [40, 900, 120] {
            latency.add(micros);
        }
        assert_eq!(
            latency,
            Latency {
                events: 3,
                slowest_us: 900
            }
        );
    }

    #[test]
    fn command_codes_round_trip() {
        for command in [
            Command::Lock,
            Command::Minimize,
            Command::NextAppWindow,
            Command::SwitchLanguage,
            Command::MouseHook(false),
            Command::MouseHook(true),
        ] {
            assert_eq!(command_from(command_code(command)), Some(command));
        }
        assert_eq!(command_from(0), None);
    }
}
