//! What the window in focus is: which app, whether it's excluded, and whether it's elevated.

#![allow(unsafe_code)]

use std::sync::OnceLock;

use crate::diag::PauseRule;
use crate::win;
use rekey_core::engine::Mode;
use rekey_core::{App, Exclusions, is_paused_app};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetDesktopWindow, GetShellWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsZoomed, WS_CAPTION,
};

/// The window in focus, as the hook sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Focus {
    pub path: String,
    pub app: App,
    /// Whether the window covers its monitor like a full-screen or borderless game.
    pub full_screen: bool,
    pub excluded: bool,
    /// Which rule made `excluded` true, for diagnostics.
    pub paused_by: Option<PauseRule>,
    pub elevated: bool,
}

impl Focus {
    pub fn mode(&self, paused: bool) -> Mode {
        if paused {
            Mode::Off
        } else if self.elevated {
            Mode::Elevated
        } else if self.excluded {
            Mode::Excluded
        } else {
            Mode::Active
        }
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// The app a program and its window class stand for, where rekey has per-app shortcuts.
pub fn app_for(path: &str, class: &str) -> App {
    let file = file_name(path);
    if file.eq_ignore_ascii_case("explorer.exe") && class == "CabinetWClass" {
        App::Explorer
    } else if file.eq_ignore_ascii_case("WindowsTerminal.exe") {
        App::Terminal
    } else {
        App::Other
    }
}

/// Whether a window's rectangle covers its whole monitor.
pub fn covers(window: (i32, i32, i32, i32), monitor: (i32, i32, i32, i32)) -> bool {
    window.0 <= monitor.0 && window.1 <= monitor.1 && window.2 >= monitor.2 && window.3 >= monitor.3
}

/// Whether the program is Explorer, whose transparent, topmost shell surfaces cover the whole
/// monitor and take focus without being an app.
pub fn is_shell(path: &str) -> bool {
    file_name(path).eq_ignore_ascii_case("explorer.exe")
}

/// Windows that belong to the desktop or the shell, never a full-screen app.
fn is_desktop(hwnd: HWND, class: &str) -> bool {
    // SAFETY: neither call takes arguments.
    let (desktop, shell) = unsafe { (GetDesktopWindow(), GetShellWindow()) };
    hwnd == desktop || hwnd == shell || matches!(class, "Progman" | "WorkerW" | "Shell_TrayWnd")
}

fn rect_tuple(rect: &RECT) -> (i32, i32, i32, i32) {
    (rect.left, rect.top, rect.right, rect.bottom)
}

/// Whether a window that covers its monitor counts as full screen. A maximized window with a
/// title bar spills its frame past the screen edges, so only a borderless one counts.
pub fn full_screen_shape(covers_monitor: bool, maximized: bool, title_bar: bool) -> bool {
    covers_monitor && !(maximized && title_bar)
}

fn is_full_screen(hwnd: HWND, class: &str) -> bool {
    if is_desktop(hwnd, class) {
        return false;
    }
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `rect` is a valid out pointer.
    if unsafe { GetWindowRect(hwnd, &raw mut rect) } == 0 {
        return false;
    }
    // SAFETY: MonitorFromWindow returns null for a window on no monitor.
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) };
    if monitor.is_null() {
        return false;
    }
    let mut info = MONITORINFO {
        cbSize: u32::try_from(size_of::<MONITORINFO>()).unwrap_or(0),
        rcMonitor: rect,
        rcWork: rect,
        dwFlags: 0,
    };
    // SAFETY: `info.cbSize` is set as GetMonitorInfoW requires.
    if unsafe { GetMonitorInfoW(monitor, &raw mut info) } == 0 {
        return false;
    }
    // SAFETY: both calls only read the window's state.
    let (maximized, style) = unsafe {
        (
            IsZoomed(hwnd) != 0,
            GetWindowLongPtrW(hwnd, GWL_STYLE).cast_unsigned(),
        )
    };
    full_screen_shape(
        covers(rect_tuple(&rect), rect_tuple(&info.rcMonitor)),
        maximized,
        style & WS_CAPTION as usize == WS_CAPTION as usize,
    )
}

/// Closes a handle when dropped.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle came from an Open* call and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn token_elevated(process: HANDLE) -> Result<bool, u32> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `token` is a valid out pointer.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) } == 0 {
        return Err(win::last_error());
    }
    let token = Owned(token);
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut len = 0u32;
    // SAFETY: the buffer and its length describe `elevation`.
    let ok = unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            (&raw mut elevation).cast(),
            u32::try_from(size_of::<TOKEN_ELEVATION>()).unwrap_or(0),
            &raw mut len,
        )
    };
    if ok == 0 {
        return Err(win::last_error());
    }
    Ok(elevation.TokenIsElevated != 0)
}

/// Whether Rekey itself runs elevated, which it does only with no standard-user token to
/// switch to, as with UAC off.
pub fn self_elevated() -> bool {
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no closing.
    token_elevated(unsafe { GetCurrentProcess() }).unwrap_or(false)
}

/// Whether an elevated window in focus hides keys from the hook. It doesn't when Rekey runs
/// elevated too, since Windows hides only a higher integrity level's keys.
fn elevation_hides_keys(window_elevated: bool) -> bool {
    static REKEY_ELEVATED: OnceLock<bool> = OnceLock::new();
    window_elevated && !*REKEY_ELEVATED.get_or_init(self_elevated)
}

/// The program's full path, and whether it runs elevated.
fn inspect_process(pid: u32) -> (String, bool) {
    // SAFETY: OpenProcess returns null on failure.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return (String::new(), win::last_error() == ERROR_ACCESS_DENIED);
    }
    let process = Owned(process);
    let mut buffer = [0u16; 1024];
    let mut len = 1024u32;
    // SAFETY: `len` holds the buffer's length in characters.
    let path = if unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            buffer.as_mut_ptr(),
            &raw mut len,
        )
    } != 0
    {
        String::from_utf16_lossy(&buffer[..len as usize])
    } else {
        String::new()
    };
    let elevated = match token_elevated(process.0) {
        Ok(elevated) => elevated,
        Err(code) => code == ERROR_ACCESS_DENIED,
    };
    (path, elevated)
}

/// Looks up the window in focus. Slow enough that the hook callback must never call it.
pub fn inspect(hwnd: HWND, exclusions: &Exclusions) -> Focus {
    if hwnd.is_null() {
        return Focus::default();
    }
    let mut pid = 0u32;
    // SAFETY: `pid` is a valid out pointer.
    unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
    let (path, elevated) = inspect_process(pid);
    let class = win::class_name(hwnd);
    let full_screen = !is_shell(&path) && is_full_screen(hwnd, &class);
    let excluded = is_paused_app(&path, full_screen, exclusions);
    let paused_by = excluded.then(|| pause_rule(&path, exclusions));
    Focus {
        app: app_for(&path, &class),
        path,
        full_screen,
        excluded,
        paused_by,
        elevated: elevation_hides_keys(elevated),
    }
}

/// Which rule pauses a program that `is_paused_app` paused. Excluded apps pause at any
/// size; otherwise the window is full screen, and the library rule or the any-full-screen
/// rule applies.
fn pause_rule(path: &str, exclusions: &Exclusions) -> PauseRule {
    if is_paused_app(path, false, exclusions) {
        return PauseRule::ExcludedApp;
    }
    let libraries_only = Exclusions {
        full_screen: false,
        ..exclusions.clone()
    };
    if is_paused_app(path, true, &libraries_only) {
        PauseRule::GameLibrary
    } else {
        PauseRule::FullScreen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_by_program_and_class() {
        assert_eq!(
            app_for(r"C:\Windows\explorer.exe", "CabinetWClass"),
            App::Explorer
        );
        assert_eq!(app_for(r"C:\Windows\Explorer.EXE", "Progman"), App::Other);
        assert_eq!(
            app_for(
                r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal\WindowsTerminal.exe",
                "CASCADIA_HOSTING_WINDOW_CLASS"
            ),
            App::Terminal
        );
        assert_eq!(
            app_for(
                r"C:\Program Files\Mozilla Firefox\firefox.exe",
                "MozillaWindowClass"
            ),
            App::Other
        );
        assert_eq!(app_for("", ""), App::Other);
    }

    #[test]
    fn explorer_is_never_full_screen() {
        assert!(is_shell(r"C:\WINDOWS\Explorer.EXE"));
        assert!(!is_shell(r"D:\Games\explorer-quest.exe"));
    }

    #[test]
    fn pause_rules_name_why() {
        let exclusions = Exclusions {
            apps: vec!["player.exe".into()],
            full_screen: true,
            ..Exclusions::default()
        };
        assert_eq!(
            pause_rule(r"C:\Apps\player.exe", &exclusions),
            PauseRule::ExcludedApp
        );
        assert_eq!(
            pause_rule(r"D:\Steam\steamapps\common\G\g.exe", &exclusions),
            PauseRule::GameLibrary
        );
        assert_eq!(
            pause_rule(r"C:\Apps\video.exe", &exclusions),
            PauseRule::FullScreen
        );
    }

    #[test]
    fn maximized_windows_count_only_without_a_title_bar() {
        assert!(full_screen_shape(true, false, true));
        assert!(full_screen_shape(true, true, false));
        assert!(!full_screen_shape(true, true, true));
        assert!(!full_screen_shape(false, false, false));
    }

    #[test]
    fn full_screen_covers_the_monitor() {
        let monitor = (0, 0, 2560, 1440);
        assert!(covers((0, 0, 2560, 1440), monitor));
        assert!(covers((-1, -1, 2561, 1441), monitor));
        assert!(!covers((0, 0, 2560, 1400), monitor));
        assert!(!covers((2560, 0, 5120, 1440), monitor));
    }

    #[test]
    fn mode_from_pause_elevation_and_exclusions() {
        let mut focus = Focus::default();
        assert_eq!(focus.mode(false), Mode::Active);
        assert_eq!(focus.mode(true), Mode::Off);
        focus.excluded = true;
        assert_eq!(focus.mode(false), Mode::Excluded);
        focus.elevated = true;
        assert_eq!(focus.mode(false), Mode::Elevated);
        assert_eq!(focus.mode(true), Mode::Off);
    }

    #[test]
    fn inspects_the_own_process() {
        let (path, elevated) = inspect_process(std::process::id());
        assert!(path.to_lowercase().ends_with(".exe"), "{path}");
        assert_eq!(elevated, self_elevated());
    }
}
