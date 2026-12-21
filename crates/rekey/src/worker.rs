//! The worker thread: everything slow or able to block that the hook thread must not wait on.
//! It watches focus and desktop switches, inspects the program in focus, and runs commands.

#![allow(unsafe_code)]

use crate::diag::{self, Event, ResetCause};
use crate::focus;
use crate::hook::{HookSender, Request};
use crate::log::log;
use crate::{actions, win};
use rekey_core::{Command, Exclusions};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_READOBJECTS, GetThreadDesktop, GetUserObjectInformationW, HDESK,
    OpenInputDesktop, UOI_NAME,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_FOREGROUND, GetForegroundWindow,
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostMessageW, PostThreadMessageW,
    WINEVENT_OUTOFCONTEXT, WM_APP,
};

/// Thread message: jobs are waiting in the channel.
const WM_WAKE: u32 = WM_APP + 1;
/// Thread message: run the command whose code is in `wParam`.
pub const WM_RUN_COMMAND: u32 = WM_APP + 2;
/// Sent to the daemon window when an excluded app gains or loses focus; `wParam` is 1 for an
/// excluded app.
pub const WM_EXCLUDED_CHANGED: u32 = WM_APP + 20;

/// Whether the window in focus belongs to an elevated program. The low-level hook sees no keys
/// typed there, so the hook watchdog ignores them.
pub static FOCUS_ELEVATED: AtomicBool = AtomicBool::new(false);

#[derive(Debug)]
enum Job {
    Exclusions(Exclusions),
    Quit,
}

#[derive(Debug)]
pub struct Worker {
    thread_id: u32,
    jobs: Sender<Job>,
    handle: Option<JoinHandle<()>>,
}

struct Setup {
    exclusions: Exclusions,
    hook: HookSender,
    daemon: usize,
    dry_run: bool,
    trace: bool,
}

#[allow(clippy::struct_excessive_bools)]
struct State {
    exclusions: Exclusions,
    hook: HookSender,
    daemon: usize,
    excluded: bool,
    dry_run: bool,
    trace: bool,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

impl Worker {
    pub fn start(
        exclusions: Exclusions,
        hook: HookSender,
        daemon: HWND,
        dry_run: bool,
        trace: bool,
    ) -> Result<Self, String> {
        let (jobs, inbox) = channel();
        let (ready, started) = channel();
        let setup = Setup {
            exclusions,
            hook,
            daemon: daemon as usize,
            dry_run,
            trace,
        };
        let handle = std::thread::Builder::new()
            .name("worker".into())
            .spawn(move || run(setup, &inbox, &ready))
            .map_err(|error| error.to_string())?;
        let thread_id = started.recv().map_err(|error| error.to_string())?;
        Ok(Self {
            thread_id,
            jobs,
            handle: Some(handle),
        })
    }

    pub fn thread_id(&self) -> u32 {
        self.thread_id
    }

    fn send(&self, job: Job) {
        if self.jobs.send(job).is_ok() {
            // SAFETY: posting to a thread that has ended fails harmlessly.
            unsafe { PostThreadMessageW(self.thread_id, WM_WAKE, 0, 0) };
        }
    }

    pub fn set_exclusions(&self, exclusions: Exclusions) {
        self.send(Job::Exclusions(exclusions));
    }

    pub fn stop(mut self) {
        self.send(Job::Quit);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn run(setup: Setup, inbox: &Receiver<Job>, ready: &Sender<u32>) {
    // SAFETY: MSG is plain data, and all zeros is a valid value.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: PeekMessageW creates this thread's message queue so thread messages can arrive.
    unsafe {
        PeekMessageW(
            &raw mut msg,
            std::ptr::null_mut(),
            WM_APP,
            WM_APP,
            PM_NOREMOVE,
        );
    }
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            exclusions: setup.exclusions,
            hook: setup.hook,
            daemon: setup.daemon,
            excluded: false,
            dry_run: setup.dry_run,
            trace: setup.trace,
        });
    });
    let hooks = [EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_DESKTOPSWITCH].map(|event| {
        // SAFETY: `event_proc` has the signature an out-of-context event hook needs.
        let hook = unsafe {
            SetWinEventHook(
                event,
                event,
                std::ptr::null_mut(),
                Some(event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_null() {
            log!(
                "error: couldn't watch event {event:#x}: code {}",
                win::last_error()
            );
        }
        hook
    });
    // SAFETY: GetForegroundWindow takes no arguments.
    focus_on(unsafe { GetForegroundWindow() });
    // SAFETY: GetCurrentThreadId takes no arguments.
    let _ = ready.send(unsafe { GetCurrentThreadId() });

    // SAFETY: `msg` is a valid MSG for the loop to fill.
    'messages: while unsafe { GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        if msg.hwnd.is_null() && msg.message == WM_WAKE {
            while let Ok(job) = inbox.try_recv() {
                match job {
                    Job::Exclusions(exclusions) => {
                        with_state(|state| state.exclusions = exclusions);
                        // SAFETY: GetForegroundWindow takes no arguments.
                        focus_on(unsafe { GetForegroundWindow() });
                    }
                    Job::Quit => break 'messages,
                }
            }
        } else if msg.hwnd.is_null() && msg.message == WM_RUN_COMMAND {
            if let Some(command) = crate::hook::command_from(msg.wParam) {
                run_command(command);
            }
        } else {
            // SAFETY: `msg` came from GetMessageW.
            unsafe { DispatchMessageW(&raw const msg) };
        }
    }
    for hook in hooks {
        if !hook.is_null() {
            // SAFETY: the hook was set on this thread.
            unsafe { UnhookWinEvent(hook) };
        }
    }
    STATE.with(|state| state.borrow_mut().take());
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|state| state.try_borrow_mut().ok()?.as_mut().map(f))
}

fn run_command(command: Command) {
    let Some((dry_run, trace)) = with_state(|state| (state.dry_run, state.trace)) else {
        return;
    };
    diag::note(&Event::Command(command));
    actions::run(command, dry_run, trace);
}

/// Classifies the window in focus and tells the hook thread, and the daemon when an
/// excluded app gains or loses focus.
fn focus_on(window: HWND) {
    let Some(exclusions) = with_state(|state| state.exclusions.clone()) else {
        return;
    };
    let focus = focus::inspect(window, &exclusions);
    FOCUS_ELEVATED.store(focus.elevated, Ordering::Relaxed);
    diag::note(&Event::Focus {
        exe: diag::exe_name(&focus.path),
        full_screen: focus.full_screen,
        elevated: focus.elevated,
        paused_by: focus.paused_by,
    });
    with_state(|state| {
        if state.trace {
            log!(
                "focus: {:?} excluded={} elevated={}",
                focus.path,
                focus.excluded,
                focus.elevated
            );
        }
        if state.excluded != focus.excluded {
            state.excluded = focus.excluded;
            // SAFETY: posting to a window that has gone away fails harmlessly.
            unsafe {
                PostMessageW(
                    state.daemon as HWND,
                    WM_EXCLUDED_CHANGED,
                    usize::from(focus.excluded),
                    0,
                );
            }
        }
        state.hook.send(Request::Focus(focus));
    });
}

fn desktop_name(desktop: HDESK) -> String {
    let mut buffer = [0u16; 128];
    let mut needed = 0u32;
    // SAFETY: the buffer and its size in bytes describe `buffer`.
    let ok = unsafe {
        GetUserObjectInformationW(
            desktop,
            UOI_NAME,
            buffer.as_mut_ptr().cast(),
            u32::try_from(size_of_val(&buffer)).unwrap_or(0),
            &raw mut needed,
        )
    };
    if ok == 0 {
        return String::new();
    }
    let len = buffer.iter().position(|unit| *unit == 0).unwrap_or(0);
    String::from_utf16_lossy(&buffer[..len])
}

/// Whether keyboard input goes to rekey's own desktop, rather than the secure desktop that
/// Ctrl+Alt+Del, UAC, and the lock screen use.
fn input_desktop_is_ours() -> bool {
    // SAFETY: the desktop handle is closed below; the thread's own desktop needs no closing.
    unsafe {
        let input = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if input.is_null() {
            return false;
        }
        let same = desktop_name(input) == desktop_name(GetThreadDesktop(GetCurrentThreadId()));
        CloseDesktop(input);
        same
    }
}

unsafe extern "system" fn event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if event == EVENT_SYSTEM_DESKTOPSWITCH {
        // Hooks don't run on the secure desktop, so keys released there never reached the
        // engine. Start clean once input is back.
        if input_desktop_is_ours() {
            with_state(|state| state.hook.send(Request::Reset(ResetCause::DesktopSwitch)));
            // SAFETY: GetForegroundWindow takes no arguments.
            focus_on(unsafe { GetForegroundWindow() });
        }
    } else {
        focus_on(hwnd);
    }
}
