//! The hook thread: the keyboard hook, the mouse hook while Cmd is held, the focus watch,
//! and the engine. The engine lives only on this thread.

#![allow(unsafe_code)]

use crate::focus::{self, Focus};
use crate::lang::Toggle;
use crate::log::log;
use crate::{actions, win};
use rekey_core::engine::{Context, Decision, Engine, KeyEvent, MARKER, Mode, MouseButton, Output};
use rekey_core::{Command, Config, keys};
use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC_EX, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEINPUT, MapVirtualKeyW, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetForegroundWindow, GetMessageW,
    HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW,
    PostMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT, WM_APP, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
};

/// Thread message: requests are waiting in the channel.
const WM_WAKE: u32 = WM_APP + 1;
/// Thread message: run the command whose code is in `wParam`.
const WM_COMMAND_RUN: u32 = WM_APP + 2;
/// Thread message: send the outputs the mouse hook held back.
const WM_FLUSH: u32 = WM_APP + 3;
/// Sent to the daemon window when a game gains or loses focus; `wParam` is 1 for a game.
pub const WM_GAME_CHANGED: u32 = WM_APP + 20;

/// Work the daemon hands the hook thread.
#[derive(Debug)]
pub enum Request {
    Config(Config),
    Lang(Toggle),
    Pause(bool),
    /// The screen unlocked: forget every held key.
    Reset,
    Quit,
}

#[derive(Debug)]
pub struct HookThread {
    thread_id: u32,
    requests: Sender<Request>,
    handle: Option<JoinHandle<()>>,
}

struct Setup {
    config: Config,
    lang: Toggle,
    daemon: usize,
    dry_run: bool,
}

impl HookThread {
    /// Starts the thread and waits until the keyboard hook is in.
    pub fn start(
        config: Config,
        lang: Toggle,
        daemon: HWND,
        dry_run: bool,
    ) -> Result<Self, String> {
        let (requests, inbox) = channel();
        let (ready, started) = channel();
        let setup = Setup {
            config,
            lang,
            daemon: daemon as usize,
            dry_run,
        };
        let handle = std::thread::Builder::new()
            .name("hook".into())
            .spawn(move || run(setup, &inbox, &ready))
            .map_err(|error| error.to_string())?;
        let thread_id = started.recv().map_err(|error| error.to_string())??;
        Ok(Self {
            thread_id,
            requests,
            handle: Some(handle),
        })
    }

    pub fn send(&self, request: Request) {
        if self.requests.send(request).is_ok() {
            // SAFETY: posting to a thread that has ended fails harmlessly.
            unsafe { PostThreadMessageW(self.thread_id, WM_WAKE, 0, 0) };
        }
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
#[allow(clippy::struct_excessive_bools)]
struct State {
    engine: Engine,
    config: Config,
    focus: Focus,
    paused: bool,
    rekey_elevated: bool,
    daemon: usize,
    dry_run: bool,
    trace: bool,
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
pub struct Pending(Vec<Output>);

impl Pending {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn queue(&mut self, outputs: impl IntoIterator<Item = Output>) -> Verdict {
        let wake = self.0.is_empty();
        self.0.extend(outputs);
        if wake && !self.0.is_empty() {
            Verdict::BlockAndWake
        } else {
            Verdict::Block
        }
    }

    /// A mouse button event and the engine's decision on it.
    pub fn mouse(&mut self, decision: Decision, button: MouseButton, down: bool) -> Verdict {
        match decision {
            Decision::Swallow(outputs) => self.queue(outputs),
            Decision::Pass if self.0.is_empty() => Verdict::Pass,
            Decision::Pass => self.queue([Output::Mouse { button, down }]),
        }
    }

    /// A key event that arrived while outputs wait, and the engine's decision on it.
    pub fn key_behind(&mut self, decision: Decision, vk: u16, down: bool) -> Verdict {
        match decision {
            Decision::Swallow(outputs) => self.queue(outputs),
            Decision::Pass => self.queue([Output::Key { vk, down }]),
        }
    }

    pub fn take(&mut self) -> Vec<Output> {
        std::mem::take(&mut self.0)
    }
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static PENDING: RefCell<Pending> = const { RefCell::new(Pending(Vec::new())) };
    static BATCH: RefCell<Vec<INPUT>> = const { RefCell::new(Vec::new()) };
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|state| state.try_borrow_mut().ok()?.as_mut().map(f))
}

fn run(setup: Setup, inbox: &Receiver<Request>, ready: &Sender<Result<u32, String>>) {
    let mut msg = empty_msg();
    // SAFETY: PeekMessageW creates this thread's message queue so thread messages can arrive.
    unsafe {
        PeekMessageW(
            &raw mut msg,
            std::ptr::null_mut(),
            WM_APP,
            WM_APP,
            PM_NOREMOVE,
        )
    };
    // SAFETY: a null module name gives rekey's own module.
    let module = unsafe { GetModuleHandleW(std::ptr::null()) };
    // SAFETY: `keyboard_proc` has the signature a low-level hook needs.
    let keyboard = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0) };
    if keyboard.is_null() {
        let _ = ready.send(Err(format!(
            "couldn't install the keyboard hook: code {}",
            win::last_error()
        )));
        return;
    }
    let rekey_elevated = focus::self_elevated();
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            engine: Engine::new(setup.config.groups, setup.lang.hotkey()),
            config: setup.config,
            focus: Focus::default(),
            paused: false,
            rekey_elevated,
            daemon: setup.daemon,
            dry_run: setup.dry_run,
            trace: rekey_core::ipc::trace_enabled(),
            mouse_hook: std::ptr::null_mut(),
        });
    });
    // SAFETY: `focus_proc` has the signature an out-of-context event hook needs.
    let focus_hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            std::ptr::null_mut(),
            Some(focus_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    if focus_hook.is_null() {
        log!(
            "error: couldn't watch focus changes: code {}",
            win::last_error()
        );
    }
    refresh_focus();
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
        } else if msg.hwnd.is_null() && msg.message == WM_COMMAND_RUN {
            if let Some(command) = command_from(msg.wParam) {
                run_command(command);
            }
        } else {
            // SAFETY: `msg` came from GetMessageW.
            unsafe { DispatchMessageW(&raw const msg) };
        }
    }

    let outputs = with_state(|state| state.engine.reset()).unwrap_or_default();
    send_in_order(outputs);
    set_mouse_hook(false);
    // SAFETY: the hooks were installed above on this thread.
    unsafe {
        if !focus_hook.is_null() {
            UnhookWinEvent(focus_hook);
        }
        UnhookWindowsHookEx(keyboard);
    }
    STATE.with(|state| state.borrow_mut().take());
    log!("hook removed");
}

/// Handles every waiting request. Returns false on `Quit`.
fn handle_requests(inbox: &Receiver<Request>) -> bool {
    while let Ok(request) = inbox.try_recv() {
        match request {
            Request::Config(config) => {
                with_state(|state| {
                    state.engine.set_groups(config.groups);
                    state.config = config;
                });
                refresh_focus();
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
            Request::Reset => {
                let outputs = with_state(|state| state.engine.reset()).unwrap_or_default();
                send_in_order(outputs);
            }
            Request::Quit => return false,
        }
    }
    true
}

fn refresh_focus() {
    // SAFETY: GetForegroundWindow takes no arguments.
    focus_on(unsafe { GetForegroundWindow() });
}

fn focus_on(window: HWND) {
    let Some((games, rekey_elevated)) =
        with_state(|state| (state.config.games.clone(), state.rekey_elevated))
    else {
        return;
    };
    let focus = focus::inspect(window, &games, rekey_elevated);
    let changed = with_state(|state| {
        if state.trace {
            log!(
                "focus: {:?} game={} elevated={}",
                focus.path,
                focus.game,
                focus.elevated
            );
        }
        let changed = (state.focus.game != focus.game).then_some((state.daemon, focus.game));
        let before = state.context().mode;
        state.focus = focus;
        (changed, state.release_on_leaving_active(before))
    });
    let Some((changed, outputs)) = changed else {
        return;
    };
    send_in_order(outputs);
    if let Some((daemon, game)) = changed {
        // SAFETY: posting to a window that has gone away fails harmlessly.
        unsafe { PostMessageW(daemon as HWND, WM_GAME_CHANGED, usize::from(game), 0) };
    }
}

unsafe extern "system" fn focus_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    focus_on(hwnd);
}

fn run_command(command: Command) {
    match command {
        Command::MouseHook(on) => set_mouse_hook(on),
        other => {
            let (dry_run, trace) =
                with_state(|state| (state.dry_run, state.trace)).unwrap_or((true, false));
            actions::run(other, dry_run, trace);
        }
    }
}

fn set_mouse_hook(on: bool) {
    with_state(|state| {
        if on && state.mouse_hook.is_null() {
            // SAFETY: `mouse_proc` has the signature a low-level hook needs.
            state.mouse_hook = unsafe {
                SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(mouse_proc),
                    GetModuleHandleW(std::ptr::null()),
                    0,
                )
            };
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

fn empty_msg() -> MSG {
    // SAFETY: MSG is plain data, and all zeros is a valid value.
    unsafe { std::mem::zeroed() }
}

fn key_input(vk: u16, down: bool) -> INPUT {
    // SAFETY: MapVirtualKeyW only reads the keyboard layout.
    let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC_EX) };
    let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
    if keys::is_extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                #[allow(clippy::cast_possible_truncation)]
                wScan: (scan & 0xFF) as u16,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: MARKER,
            },
        },
    }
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

/// Sends key and mouse outputs in one `SendInput` per run, and posts commands to run after
/// the hook callback returns.
fn send_outputs(outputs: Vec<Output>) {
    BATCH.with(|batch| {
        let Ok(mut batch) = batch.try_borrow_mut() else {
            return;
        };
        for output in outputs {
            match output {
                Output::Key { vk, down } => batch.push(key_input(vk, down)),
                Output::Mouse { button, down } => batch.push(mouse_input(button, down)),
                Output::Command(command) => {
                    flush(&mut batch);
                    // SAFETY: posting a thread message to the current thread.
                    unsafe {
                        PostThreadMessageW(
                            GetCurrentThreadId(),
                            WM_COMMAND_RUN,
                            command_code(command),
                            0,
                        )
                    };
                }
            }
        }
        flush(&mut batch);
    });
}

/// Sends whatever the mouse hook held back, then `outputs`. For use outside hook callbacks.
fn send_in_order(outputs: Vec<Output>) {
    let mut all = PENDING.with(|pending| pending.borrow_mut().take());
    all.extend(outputs);
    send_outputs(all);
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

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION.cast_signed() {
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
            let decision = with_state(|state| {
                let decision = state.engine.on_key(event, &state.context());
                if state.trace {
                    log!("key {event:?} -> {decision:?}");
                }
                decision
            })
            .unwrap_or(Decision::Pass);
            let queued = PENDING.with(|pending| {
                let mut pending = pending.borrow_mut();
                if pending.is_empty() {
                    Err(decision)
                } else {
                    Ok(pending.key_behind(decision, event.vk, event.down))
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
        let button = match u32::try_from(wparam).unwrap_or(0) {
            WM_LBUTTONDOWN | WM_LBUTTONUP => Some(MouseButton::Left),
            WM_RBUTTONDOWN | WM_RBUTTONUP => Some(MouseButton::Right),
            WM_MBUTTONDOWN | WM_MBUTTONUP => Some(MouseButton::Middle),
            _ => None,
        };
        if let Some(button) = button
            && info.dwExtraInfo != MARKER
        {
            let down = matches!(
                u32::try_from(wparam).unwrap_or(0),
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
            );
            let decision = with_state(|state| state.engine.on_mouse_button(button, down))
                .unwrap_or(Decision::Pass);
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

    fn key(vk: u16, down: bool) -> Output {
        Output::Key { vk, down }
    }

    fn click(down: bool) -> Output {
        Output::Mouse {
            button: MouseButton::Left,
            down,
        }
    }

    #[test]
    fn a_swallowed_click_queues_and_wakes_once() {
        let mut pending = Pending::default();
        let ctrl_click = Decision::Swallow(vec![key(0xA2, true), click(true)]);
        assert_eq!(
            pending.mouse(ctrl_click, MouseButton::Left, true),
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
    fn keys_queue_behind_a_held_back_click() {
        let mut pending = Pending::default();
        pending.mouse(
            Decision::Swallow(vec![click(true)]),
            MouseButton::Left,
            true,
        );
        assert_eq!(
            pending.key_behind(Decision::Pass, 0x41, true),
            Verdict::Block
        );
        assert_eq!(
            pending.key_behind(Decision::Swallow(vec![key(0xA2, false)]), 0x5B, false),
            Verdict::Block
        );
        assert_eq!(
            pending.take(),
            [click(true), key(0x41, true), key(0xA2, false)]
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
