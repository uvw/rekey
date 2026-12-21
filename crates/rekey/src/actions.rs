//! The commands the engine asks for that act on windows instead of sending keys.

#![allow(unsafe_code)]

use crate::log::log;
use crate::win;
use rekey_core::Command;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::System::Shutdown::LockWorkStation;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetForegroundWindow, GetWindow, GetWindowLongPtrW,
    GetWindowThreadProcessId, HKL_NEXT, INPUTLANGCHANGE_FORWARD, IsIconic, IsWindowVisible,
    PostMessageW, SC_MINIMIZE, SW_RESTORE, SetForegroundWindow, ShowWindowAsync,
    WM_INPUTLANGCHANGEREQUEST, WM_SYSCOMMAND, WS_EX_TOOLWINDOW,
};

/// Runs a command, or only logs it when `dry_run` is set for tests. Tracing logs it here too.
/// Diagnostic logging records every command but the language switch, separately.
pub fn run(command: Command, dry_run: bool, trace: bool) {
    if dry_run || trace {
        log!("command: {command:?}");
    }
    if dry_run {
        return;
    }
    match command {
        Command::Lock => {
            // SAFETY: LockWorkStation takes no arguments.
            if unsafe { LockWorkStation() } == 0 {
                log!("error: couldn't lock the PC: code {}", win::last_error());
            }
        }
        Command::Minimize => post_to_foreground(WM_SYSCOMMAND, SC_MINIMIZE as usize, 0),
        Command::SwitchLanguage => {
            post_to_foreground(
                WM_INPUTLANGCHANGEREQUEST,
                INPUTLANGCHANGE_FORWARD as usize,
                HKL_NEXT.cast_signed() as LPARAM,
            );
        }
        Command::NextAppWindow => next_app_window(),
        Command::MouseHook(_) => {}
    }
}

fn post_to_foreground(message: u32, wparam: usize, lparam: LPARAM) {
    // SAFETY: posting to a window that has gone away fails harmlessly.
    unsafe {
        let window = GetForegroundWindow();
        if !window.is_null() {
            PostMessageW(window, message, wparam, lparam);
        }
    }
}

/// The window to activate next, given windows in Z-order from the top. Activating the bottom
/// one each time visits every window in turn.
pub fn pick_next<T: Copy + PartialEq>(windows: &[T], current: T) -> Option<T> {
    windows
        .iter()
        .rev()
        .copied()
        .find(|window| *window != current)
}

struct Search {
    pid: u32,
    class: String,
    found: Vec<HWND>,
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: the buffer and its size describe `cloaked`.
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&raw mut cloaked).cast(),
            u32::try_from(size_of::<u32>()).unwrap_or(0),
        )
    };
    result == 0 && cloaked != 0
}

/// A window the user can switch to: visible, not a tool window, not owned, and not cloaked
/// on another virtual desktop.
fn is_switchable(hwnd: HWND) -> bool {
    // SAFETY: each call only reads the window's state.
    let shown = unsafe {
        IsWindowVisible(hwnd) != 0
            && GetWindow(hwnd, GW_OWNER).is_null()
            && (GetWindowLongPtrW(hwnd, GWL_EXSTYLE).cast_unsigned() & WS_EX_TOOLWINDOW as usize)
                == 0
    };
    shown && !is_cloaked(hwnd)
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> i32 {
    // SAFETY: `lparam` is the `Search` that `next_app_window` passed to EnumWindows.
    let search = unsafe { &mut *(lparam as *mut Search) };
    let mut pid = 0u32;
    // SAFETY: `pid` is a valid out pointer.
    unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
    if pid == search.pid && is_switchable(hwnd) && win::class_name(hwnd) == search.class {
        search.found.push(hwnd);
    }
    1
}

/// Activates the next window of the program in focus. Windows of the same class only, so
/// Explorer's folder windows don't cycle through the taskbar and the desktop.
fn next_app_window() {
    // SAFETY: GetForegroundWindow takes no arguments.
    let current = unsafe { GetForegroundWindow() };
    if current.is_null() {
        return;
    }
    let mut search = Search {
        pid: 0,
        class: win::class_name(current),
        found: Vec::new(),
    };
    // SAFETY: `search.pid` is a valid out pointer, and `search` outlives EnumWindows.
    unsafe {
        GetWindowThreadProcessId(current, &raw mut search.pid);
        EnumWindows(Some(collect), (&raw mut search) as LPARAM);
    }
    if let Some(target) = pick_next(&search.found, current) {
        activate(target, current);
    }
}

fn activate(target: HWND, current: HWND) {
    // Windows only lets the program in focus move focus, so rekey joins its input queue
    // for the call.
    // SAFETY: plain calls on window handles and thread ids; the attach is undone below.
    unsafe {
        if IsIconic(target) != 0 {
            ShowWindowAsync(target, SW_RESTORE);
        }
        let own = GetCurrentThreadId();
        let theirs = GetWindowThreadProcessId(current, std::ptr::null_mut());
        let attached = theirs != own && AttachThreadInput(own, theirs, 1) != 0;
        SetForegroundWindow(target);
        if attached {
            AttachThreadInput(own, theirs, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_window_cycles_through_every_window() {
        let mut z = vec![1, 2, 3];
        let mut visited = Vec::new();
        for _ in 0..3 {
            let next = pick_next(&z, z[0]).unwrap();
            visited.push(next);
            z.retain(|w| *w != next);
            z.insert(0, next);
        }
        visited.sort_unstable();
        assert_eq!(visited, [1, 2, 3]);
    }

    #[test]
    fn next_window_needs_another_window() {
        assert_eq!(pick_next(&[7], 7), None);
        assert_eq!(pick_next::<i32>(&[], 7), None);
        assert_eq!(pick_next(&[4, 5], 9), Some(5));
    }
}
