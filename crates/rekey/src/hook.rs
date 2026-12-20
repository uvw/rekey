//! The hook thread: the keyboard hook, the mouse hook while Cmd is held, the engine, and
//! `SendInput`. Nothing else runs here, so the callbacks never wait behind slow work.

#![allow(unsafe_code)]

use crate::focus::Focus;
use crate::lang::Toggle;
use crate::log::log;
use crate::{crash, win, worker};
use rekey_core::engine::{Context, Decision, Engine, KeyEvent, MARKER, Mode, MouseButton, Output};
use rekey_core::{Command, Groups, keys};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC_EX, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEINPUT, MapVirtualKeyExW, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE,
    PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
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
    Pause(bool),
    Focus(Focus),
    /// Keys may have changed without the hook seeing them: forget every held key.
    Reset,
    /// The hook stopped seeing keys: install it again.
    Reinstall,
    /// The worker thread's id, where commands go.
    Worker(u32),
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
    pub fn start(groups: Groups, lang: Toggle, trace: bool) -> Result<Self, String> {
        let (requests, inbox) = channel();
        let (ready, started) = channel();
        let handle = std::thread::Builder::new()
            .name("hook".into())
            .spawn(move || run(groups, lang, trace, &inbox, &ready))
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

    /// When the mode just left Active, the outputs that return Windows' modifiers to what's
    /// physically held. The engine doesn't notice a mode change on its own.
    fn release_on_leaving_active(&mut self, before: Mode) -> Vec<Output> {
        if before == Mode::Active && self.context().mode != Mode::Active {
            self.engine.release_injected()
        } else {
            Vec::new()
        }
    }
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
/// hook queues instead. While anything waits here, later key and button events queue behind
/// it, so nothing reaches Windows out of order.
#[derive(Debug, Default)]
pub struct Pending(Vec<Item>);

impl Pending {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn queue(&mut self, items: impl IntoIterator<Item = Item>) -> Verdict {
        let wake = self.0.is_empty();
        self.0.extend(items);
        if wake && !self.0.is_empty() {
            Verdict::BlockAndWake
        } else {
            Verdict::Block
        }
    }

    /// A mouse button event and the engine's decision on it.
    pub fn mouse(&mut self, decision: Decision, button: MouseButton, down: bool) -> Verdict {
        match decision {
            Decision::Swallow(outputs) => self.queue(outputs.into_iter().map(Item::Output)),
            Decision::Pass if self.0.is_empty() => Verdict::Pass,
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
        std::mem::take(&mut self.0)
    }
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static PENDING: RefCell<Pending> = const { RefCell::new(Pending(Vec::new())) };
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
        } else {
            // SAFETY: `msg` came from GetMessageW.
            unsafe { DispatchMessageW(&raw const msg) };
        }
    }

    let outputs = with_state(|state| state.engine.reset()).unwrap_or_default();
    send_in_order(outputs);
    set_mouse_hook(false);
    with_state(|state| {
        if !state.keyboard_hook.is_null() {
            // SAFETY: the hook was installed on this thread.
            unsafe { UnhookWindowsHookEx(state.keyboard_hook) };
        }
    });
    STATE.with(|state| state.borrow_mut().take());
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
            Request::Pause(paused) => {
                let outputs = with_state(|state| {
                    let before = state.context().mode;
                    state.paused = paused;
                    state.release_on_leaving_active(before)
                });
                send_in_order(outputs.unwrap_or_default());
            }
            Request::Focus(focus) => {
                let outputs = with_state(|state| {
                    let before = state.context().mode;
                    state.focus = focus;
                    state.release_on_leaving_active(before)
                });
                send_in_order(outputs.unwrap_or_default());
            }
            Request::Reset => {
                let outputs = with_state(|state| state.engine.reset()).unwrap_or_default();
                send_in_order(outputs);
            }
            Request::Reinstall => reinstall(),
            Request::Worker(thread_id) => WORKER.with(|worker| worker.set(thread_id)),
            Request::Quit => return false,
        }
    }
    true
}

/// Removes and installs the hooks again after Windows dropped them, and starts the engine
/// clean, since it missed every key in between.
fn reinstall() {
    let outputs = with_state(|state| state.engine.reset()).unwrap_or_default();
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

fn flush(batch: &mut Vec<INPUT>) {
    if batch.is_empty() {
        return;
    }
    let count = u32::try_from(batch.len()).unwrap_or(0);
    // SAFETY: the pointer and count describe `batch`, and the size is one INPUT's.
    let sent = unsafe {
        SendInput(
            count,
            batch.as_ptr(),
            i32::try_from(size_of::<INPUT>()).unwrap_or(0),
        )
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

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION.cast_signed() {
        // SAFETY: GetTickCount64 takes no arguments.
        LAST_KEY_TICK.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
        // SAFETY: for HC_ACTION, `lparam` points to the event's KBDLLHOOKSTRUCT.
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if info.dwExtraInfo != MARKER {
            #[allow(clippy::cast_possible_truncation)]
            let event = KeyEvent {
                vk: info.vkCode as u16,
                scan: info.scanCode as u16,
                down: matches!(
                    u32::try_from(wparam).unwrap_or(0),
                    WM_KEYDOWN | WM_SYSKEYDOWN
                ),
            };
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

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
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
        if let Some(button) = button
            && info.dwExtraInfo != MARKER
        {
            let down = matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN);
            let decision = decide("mouse button", |state| {
                state.engine.on_mouse_button(button, down)
            });
            let verdict =
                PENDING.with(|pending| pending.borrow_mut().mouse(decision, button, down));
            if blocked(verdict) {
                return 1;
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
