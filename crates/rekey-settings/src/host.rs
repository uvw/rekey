//! The settings window: a top-level window with the page in `WebView2`.

#![allow(unsafe_code)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::time::Duration;

use rekey_core::ipc;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HANDLE, HWND,
    LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, FillRect, GetMonitorInfoW, HDC, InvalidateRect,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetDpiForWindow,
    MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, FindWindowW, GetClientRect, GetCursorPos, GetMessageW, IDC_ARROW, IsIconic,
    IsWindow, IsWindowVisible, LoadCursorW, LoadIconW, MINMAXINFO, MSG, PostMessageW,
    PostQuitMessage, RegisterClassExW, SW_RESTORE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER,
    SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, WM_CLOSE,
    WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_MOVE, WM_SETFOCUS,
    WM_SETTINGCHANGE, WM_SIZE, WNDCLASSEXW, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW,
};
use windows_sys::core::BOOL;
use windows_webview::{
    Color, Controller, ControllerOptions, Environment, EnvironmentOptions, EventRegistration,
    MoveFocusReason, PermissionState, ProcessFailedKind, ScrollBarStyle, WebResourceResponse,
};

use crate::api::{self, Api, ORIGIN};
use crate::desktop::{self, Desktop};
use crate::i18n::Catalog;
use crate::{RunError, wide};

/// The window's size and smallest size, in pixels at 100% scale.
const SIZE: (i32, i32) = (1200, 800);
const MIN_SIZE: (i32, i32) = (480, 400);
/// The page's background in each theme, as `0xRRGGBB`. The window paints it before the page
/// arrives, and the title bar takes it too.
const LIGHT_BACKGROUND: u32 = 0xF3_F3_F3;
const DARK_BACKGROUND: u32 = 0x20_20_20;

const DEVTOOLS_VAR: &str = "REKEY_SETTINGS_DEVTOOLS";
/// `WebView2` appends this variable to the browser arguments itself. The host clears it
/// unless dev tools are on, so a debugging port set in the user's environment can't expose
/// the page.
const BROWSER_ARGS_VAR: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
/// The page loads only from memory, so `SmartScreen` has nothing to check, and it would send
/// the page's URL to Microsoft.
const BROWSER_ARGS: &str = "--disable-features=msSmartScreenProtection";

struct Host {
    controller: Controller,
    _events: Vec<EventRegistration>,
    _environment: Rc<Environment>,
}

/// Why `WebView2` failed to start after [`open_page`] returned, for [`run`] to return.
type Failure = Rc<RefCell<Option<RunError>>>;

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

pub fn run(welcome: bool) -> Result<(), RunError> {
    let instance = ipc::instance();
    let class = wide(&ipc::settings_class(&instance));
    let Some(_lock) = Lock::acquire(&ipc::settings_mutex(&instance)).map_err(RunError::Other)?
    else {
        focus_existing(&class);
        return Ok(());
    };

    // SAFETY: no arguments to check. It fails harmlessly when a manifest already set it.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let catalog = Catalog::new(&api::language_setting(&ipc::config_file()));
    let title = window_title(&catalog.t("page.title"), &instance);
    let hwnd = create_window(&class, &title).map_err(RunError::Other)?;
    let failure = Failure::default();
    if let Err(error) = open_page(hwnd, instance, welcome, Rc::clone(&failure)) {
        // SAFETY: the window belongs to this thread.
        unsafe { DestroyWindow(hwnd) };
        return Err(error);
    }

    let mut message = MSG::default();
    // SAFETY: `message` outlives each call.
    while unsafe { GetMessageW(&raw mut message, null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
    failure.take().map_or(Ok(()), Err)
}

/// The settings window's single-instance mutex, held while the window is open.
struct Lock(HANDLE);

impl Lock {
    /// `None` when another process holds the lock.
    fn acquire(name: &str) -> Result<Option<Self>, String> {
        let wide_name = wide(name);
        // SAFETY: `name` is NUL-terminated. GetLastError reads this thread's last error,
        // which CreateMutexW sets to ERROR_ALREADY_EXISTS when another process holds it.
        let (handle, error) = unsafe {
            let handle = CreateMutexW(null(), 0, wide_name.as_ptr());
            (handle, GetLastError())
        };
        if handle.is_null() {
            // Opening without the lock could put two windows on one config file.
            return Err(format!(
                "can't create the settings window's lock {name}: {}",
                std::io::Error::from_raw_os_error(error.cast_signed())
            ));
        }
        if error == ERROR_ALREADY_EXISTS {
            // SAFETY: the handle is open and owned here.
            unsafe { CloseHandle(handle) };
            return Ok(None);
        }
        Ok(Some(Self(handle)))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: the handle is open and owned here.
        unsafe { CloseHandle(self.0) };
    }
}

/// Brings the other process's window to the front. It may still be creating it, so look for
/// a short while.
fn focus_existing(class: &[u16]) {
    for _ in 0..40 {
        // SAFETY: `class` is NUL-terminated; the other calls take the handle just found.
        unsafe {
            let hwnd = FindWindowW(class.as_ptr(), null());
            if !hwnd.is_null() {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetForegroundWindow(hwnd);
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The window's title: the page's, with the instance's name unless it's the default one.
fn window_title(page_title: &str, instance: &str) -> String {
    if instance == "default" {
        page_title.to_owned()
    } else {
        format!("{page_title} ({instance})")
    }
}

fn is_window(hwnd: HWND) -> bool {
    // SAFETY: IsWindow accepts any value.
    unsafe { IsWindow(hwnd) != 0 }
}

fn create_window(class: &[u16], title: &str) -> Result<HWND, String> {
    let title = wide(title);
    // SAFETY: the strings are NUL-terminated and outlive the calls. A missing icon resource
    // gives a null icon, and Windows draws its default one.
    unsafe {
        let module = GetModuleHandleW(null());
        let window_class = WNDCLASSEXW {
            cbSize: size_u32::<WNDCLASSEXW>(),
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: module,
            hIcon: LoadIconW(module, std::ptr::without_provenance(1)),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassExW(&raw const window_class) == 0
            && GetLastError() != ERROR_CLASS_ALREADY_EXISTS
        {
            return Err(format!(
                "can't register the settings window class: {}",
                last_error()
            ));
        }
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if hwnd.is_null() {
            return Err(format!(
                "can't create the settings window: {}",
                last_error()
            ));
        }
        apply_theme(hwnd);
        place(hwnd);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
        Ok(hwnd)
    }
}

#[allow(clippy::cast_possible_truncation)]
const fn size_u32<T>() -> u32 {
    size_of::<T>() as u32
}

fn last_error() -> std::io::Error {
    std::io::Error::last_os_error()
}

fn scale(value: i32, dpi: u32) -> i32 {
    value * dpi.cast_signed() / 96
}

/// Centers the window on the monitor under the mouse, which is where the tray icon was
/// clicked, and keeps it inside that monitor's work area.
fn place(hwnd: HWND) {
    // SAFETY: the out-parameters outlive the calls.
    unsafe {
        let mut cursor = POINT::default();
        GetCursorPos(&raw mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_u32::<MONITORINFO>(),
            ..Default::default()
        };
        let (mut dpi, mut unused) = (96, 96);
        if GetMonitorInfoW(monitor, &raw mut info) == 0
            || GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi, &raw mut unused) < 0
        {
            return;
        }
        let work = info.rcWork;
        let margin = scale(16, dpi);
        let width = scale(SIZE.0, dpi).min(work.right - work.left - 2 * margin);
        let height = scale(SIZE.1, dpi).min(work.bottom - work.top - 2 * margin);
        let x = work.left + (work.right - work.left - width) / 2;
        let y = work.top + (work.bottom - work.top - height) / 2;
        SetWindowPos(
            hwnd,
            null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn background() -> u32 {
    if desktop::dark_mode() {
        DARK_BACKGROUND
    } else {
        LIGHT_BACKGROUND
    }
}

/// Matches the title bar to the system theme and the page's background.
fn apply_theme(hwnd: HWND) {
    let dark = BOOL::from(desktop::dark_mode());
    let caption = colorref(background());
    // SAFETY: each attribute gets a pointer to a value of the size it expects. Older Windows
    // versions reject the attributes, which leaves the default title bar.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const dark).cast(),
            size_u32::<BOOL>(),
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR as u32,
            (&raw const caption).cast(),
            size_u32::<u32>(),
        );
    }
}

/// `0xRRGGBB` as a GDI `COLORREF`, which is `0x00BBGGRR`.
fn colorref(rgb: u32) -> u32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    u32::from_le_bytes([r, g, b, 0])
}

fn webview_color(rgb: u32) -> Color {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color { r, g, b, a: 255 }
}

/// The `WebView2` profile folder. Each named instance gets its own, so a test copy can open
/// with other browser arguments while the user's window is open.
fn webview_folder(instance: &str) -> PathBuf {
    let folder = ipc::webview_dir();
    if instance == "default" {
        return folder;
    }
    let name: String = instance
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    folder.with_file_name(format!("WebView2.{name}"))
}

/// Starts `WebView2` in the window. The page opens once `WebView2` is ready, on this thread's
/// message loop. A failure after this returns goes to `failure` and closes the window.
fn open_page(
    hwnd: HWND,
    instance: String,
    welcome: bool,
    failure: Failure,
) -> Result<(), RunError> {
    let devtools = std::env::var(DEVTOOLS_VAR).is_ok_and(|value| value == "1");
    if !devtools {
        // SAFETY: the settings process runs this before WebView2 starts any thread, and
        // nothing else in it reads the environment concurrently.
        unsafe { std::env::remove_var(BROWSER_ARGS_VAR) };
    }
    // SAFETY: no pointers to check. WebView2 needs the window's thread in a single-threaded
    // apartment.
    let hr = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
    if hr < 0 {
        return Err(RunError::Other(format!("WebView2: COM error {hr:#010x}")));
    }
    let options = EnvironmentOptions::new()
        .user_data_folder(webview_folder(&instance).display().to_string())
        .additional_browser_arguments(BROWSER_ARGS)
        .scrollbar_style(ScrollBarStyle::FluentOverlay);
    Environment::create_with_options(&options, move |environment| {
        let started = environment.map_err(unavailable).and_then(|environment| {
            let environment = Rc::new(environment);
            let kept = Rc::clone(&environment);
            let failure = Rc::clone(&failure);
            let controller_options =
                ControllerOptions::new().default_background_color(webview_color(background()));
            error(environment.create_controller_with_options_for_hwnd(
                hwnd,
                &controller_options,
                move |controller| {
                    let shown = error(controller).and_then(|controller| {
                        show_page(hwnd, kept, controller, instance, devtools, welcome)
                    });
                    if let Err(error) = shown {
                        fail(hwnd, &failure, error);
                    }
                },
            ))
        });
        if let Err(error) = started {
            fail(hwnd, &failure, error);
        }
    })
    .map_err(unavailable)
}

/// Keeps `error` for [`run`] and closes the window, unless the user closed it while `WebView2`
/// was starting.
fn fail(hwnd: HWND, failure: &Failure, error: RunError) {
    if is_window(hwnd) {
        *failure.borrow_mut() = Some(error);
        // SAFETY: the window belongs to this thread.
        unsafe { DestroyWindow(hwnd) };
    }
}

/// Sets up the browser in the new controller and opens the page.
fn show_page(
    hwnd: HWND,
    environment: Rc<Environment>,
    controller: Controller,
    instance: String,
    devtools: bool,
    welcome: bool,
) -> Result<(), RunError> {
    if !is_window(hwnd) {
        let _ = controller.close();
        return Ok(());
    }
    let webview = error(controller.webview())?;

    let settings = error(webview.settings())?;
    // Browser keys such as F5, Ctrl+P, and Ctrl+F don't fit a settings window. Editing keys
    // like Ctrl+C keep working.
    let _ = settings.set_browser_accelerator_keys_enabled(devtools);
    let _ = settings.set_dev_tools_enabled(devtools);
    let _ = settings.set_default_context_menus_enabled(devtools);
    let _ = settings.set_zoom_control_enabled(false);
    let _ = settings.set_pinch_zoom_enabled(false);
    let _ = settings.set_swipe_navigation_enabled(false);
    let _ = settings.set_status_bar_enabled(false);
    let _ = settings.set_default_script_dialogs_enabled(false);
    let _ = settings.set_general_autofill_enabled(false);
    let _ = settings.set_password_autosave_enabled(false);
    let _ = settings.set_host_objects_allowed(false);
    let _ = settings.set_web_message_enabled(false);

    // The page's title follows its language, which can change while the window is open.
    let title_instance = instance.clone();
    let on_title = move |title: String| {
        let title = wide(&window_title(&title, &title_instance));
        // SAFETY: the window belongs to this thread and `title` is NUL-terminated.
        unsafe { SetWindowTextW(hwnd, title.as_ptr()) };
    };
    let api = Api::new(Desktop::new(instance, hwnd), ipc::config_file());
    let mut events = vec![error(webview.on_web_resource_requested(
        &format!("{ORIGIN}/*"),
        move |request| {
            let response = api.handle(&request.method(), &request.uri());
            let reason = response.reason();
            let mut answer = WebResourceResponse::new(response.body)
                .status(response.status, reason)
                .content_type(response.content_type);
            for (name, value) in response.headers {
                answer = answer.header(name, value);
            }
            Some(answer)
        },
    ))?];
    events.push(error(webview.on_navigation_starting(|args| {
        if !args.uri().starts_with(&format!("{ORIGIN}/")) {
            let _ = args.set_cancel(true);
        }
    }))?);
    events.push(error(webview.on_new_window_requested(|args| {
        let _ = args.set_handled(true);
    }))?);
    events.push(error(webview.on_permission_requested(|args| {
        let _ = args.set_state(PermissionState::Deny);
    }))?);
    events.push(error(webview.on_document_title_changed(on_title))?);
    let page = webview.clone();
    events.push(error(webview.on_process_failed(
        move |args| match args.kind() {
            ProcessFailedKind::BrowserProcessExited => {
                // SAFETY: posting to a window that may be gone is harmless.
                unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
            }
            ProcessFailedKind::RenderProcessExited
            | ProcessFailedKind::RenderProcessUnresponsive => {
                let _ = page.reload();
            }
            _ => {}
        },
    ))?);

    resize(&controller, hwnd);
    let _ = controller.move_focus(MoveFocusReason::Programmatic);
    let page = if welcome {
        format!("{ORIGIN}/?welcome")
    } else {
        format!("{ORIGIN}/")
    };
    error(webview.navigate(&page))?;
    HOST.with_borrow_mut(|host| {
        *host = Some(Host {
            controller,
            _events: events,
            _environment: environment,
        });
    });
    Ok(())
}

/// An error from creating the `WebView2` environment, which fails when the runtime is missing.
fn unavailable(error: impl std::fmt::Display) -> RunError {
    RunError::WebView2Unavailable(format!("WebView2: {error}"))
}

fn error<T>(result: windows_webview::Result<T>) -> Result<T, RunError> {
    result.map_err(|e| RunError::Other(format!("WebView2: {e}")))
}

fn resize(controller: &Controller, hwnd: HWND) {
    let mut rect = RECT::default();
    // SAFETY: `rect` outlives the call.
    if unsafe { GetClientRect(hwnd, &raw mut rect) } != 0 {
        let _ = controller.set_bounds(0, 0, rect.right, rect.bottom);
    }
}

/// Runs `f` with the controller, unless there's none yet or a message arrived while another
/// handler holds it.
fn with_controller(f: impl FnOnce(&Controller)) {
    HOST.with(|host| {
        if let Ok(host) = host.try_borrow()
            && let Some(host) = host.as_ref()
        {
            f(&host.controller);
        }
    });
}

fn paint_background(hwnd: HWND, dc: HDC) {
    let mut rect = RECT::default();
    // SAFETY: `dc` is the device context the message brought; the brush is deleted after use.
    unsafe {
        GetClientRect(hwnd, &raw mut rect);
        let brush = CreateSolidBrush(colorref(background()));
        FillRect(dc, &raw const rect, brush);
        DeleteObject(brush);
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_SIZE => with_controller(|controller| resize(controller, hwnd)),
        WM_MOVE => with_controller(|controller| {
            let _ = controller.notify_parent_window_position_changed();
        }),
        WM_SETFOCUS => with_controller(|controller| {
            let _ = controller.move_focus(MoveFocusReason::Programmatic);
        }),
        WM_ERASEBKGND => {
            paint_background(hwnd, wparam as HDC);
            return 1;
        }
        WM_GETMINMAXINFO => {
            // SAFETY: the window procedure only gets this message for its own window, and
            // lParam points to a MINMAXINFO for the length of the message.
            unsafe {
                let dpi = GetDpiForWindow(hwnd).max(96);
                let info = &mut *(lparam as *mut MINMAXINFO);
                info.ptMinTrackSize = POINT {
                    x: scale(MIN_SIZE.0, dpi),
                    y: scale(MIN_SIZE.1, dpi),
                };
            }
            return 0;
        }
        // Placing the window on another monitor sends this before the window is shown, with
        // a size scaled from the wrong monitor, so only a visible window takes it.
        WM_DPICHANGED if unsafe { IsWindowVisible(hwnd) } != 0 => {
            // SAFETY: lParam points to the suggested RECT for the length of the message.
            unsafe {
                let rect = &*(lparam as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            return 0;
        }
        WM_SETTINGCHANGE if is_theme_change(lparam) => {
            apply_theme(hwnd);
            with_controller(|controller| {
                let _ = controller.set_default_background_color(webview_color(background()));
            });
            // SAFETY: the window belongs to this thread.
            unsafe { InvalidateRect(hwnd, null(), 1) };
        }
        WM_DESTROY => {
            // Taken out first: closing the controller can dispatch messages that come back
            // here.
            if let Some(host) = HOST.with(|host| host.try_borrow_mut().ok()?.take()) {
                let _ = host.controller.close();
            }
            // SAFETY: no arguments to check.
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        _ => {}
    }
    // SAFETY: forwards the message as it arrived.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Whether a `WM_SETTINGCHANGE` says the light or dark theme changed.
fn is_theme_change(lparam: LPARAM) -> bool {
    if lparam == 0 {
        return false;
    }
    let expected = wide("ImmersiveColorSet");
    // SAFETY: for this message a nonzero lParam points to a NUL-terminated string. Reading
    // stops at the first unit that differs, so it never passes that string's end.
    unsafe {
        let text = lparam as *const u16;
        for (i, unit) in expected.iter().enumerate() {
            if *text.add(i) != *unit {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_instances_get_their_own_profile() {
        let default = webview_folder("default");
        assert_eq!(default, ipc::webview_dir());
        assert_eq!(
            webview_folder("e2e"),
            default.with_file_name("WebView2.e2e")
        );
        assert_eq!(
            webview_folder(r"a\b:c"),
            default.with_file_name("WebView2.a_b_c")
        );
    }
}
