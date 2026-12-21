//! Win32 calls: the recording hooks, the test windows, injection, and the checks before a run.
//!
//! The harness installs its low-level hooks before it starts rekey. Low-level hooks run newest
//! first, so rekey sees every event first and the harness sees what rekey let through or sent.
//! The harness records that and swallows it, so no app receives it, keys rekey passes through
//! as another program's included. Only its focus taps get past. Programs that read raw input,
//! such as the Xbox Game Bar, still see the keys.

#![allow(unsafe_code)]

use crate::check::Raw;
use crate::notation::{Input, Step};
use rekey_core::keys;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::process::Child;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, GetLastError, HANDLE, HWND, LPARAM, LRESULT,
    POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::Storage::Xps::{PW_CLIENTONLY, PrintWindow};
use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_READOBJECTS, GetUserObjectInformationW, OpenInputDesktop, UOI_NAME,
};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcess, GetCurrentThreadId, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, GetKeyboardLayoutList, INPUT, INPUT_0, INPUT_KEYBOARD,
    INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT, MapVirtualKeyW, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, EnumWindows, FindWindowW, GetClassNameW, GetClientRect, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
    KBDLLHOOKSTRUCT, LLKHF_UP, MSG, PostMessageW, PostThreadMessageW, RegisterClassW,
    RegisterWindowMessageW, SMTO_ABORTIFHUNG, SPI_SETLANGTOGGLE, SW_SHOWNORMAL,
    SendMessageTimeoutW, SetCursorPos, SetForegroundWindow, SetWindowsHookExW, ShowWindow,
    SystemParametersInfoW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_CLOSE, WM_ENDSESSION, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_QUERYENDSESSION, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_XBUTTONDOWN,
    WM_XBUTTONUP, WNDCLASSW, WS_CAPTION, WS_EX_TOPMOST, WS_VISIBLE,
};

static RECORDS: Mutex<Vec<Raw>> = Mutex::new(Vec::new());
static STOP: AtomicBool = AtomicBool::new(false);
static PASS_SENT: AtomicBool = AtomicBool::new(false);
static EPOCH: OnceLock<Instant> = OnceLock::new();
/// When a stop was asked for, in milliseconds since [`EPOCH`], or 0.
static STOP_AT: AtomicU64 = AtomicU64::new(0);

/// The hooks stop swallowing after this long, in case the harness hangs with them installed.
const HOOK_LIMIT: Duration = Duration::from_secs(120);
/// The harness presses no key after this long, so nothing it sends is down when the hooks
/// stop swallowing.
const PRESS_LIMIT: Duration = Duration::from_secs(110);
/// How long the hooks keep swallowing after a stop, while the run cleans up.
const STOP_GRACE: Duration = Duration::from_secs(5);
/// Set once an emergency cleanup lets everything through, so leftover keys can be released.
static OPENED: AtomicBool = AtomicBool::new(false);
/// Set once the run has cleaned up, on its own or in an emergency.
static CLEANED: AtomicBool = AtomicBool::new(false);
/// Set once a console close, a sign-out, or a shutdown has started the cleanup.
static ENDING: AtomicBool = AtomicBool::new(false);
/// What a console close, a sign-out, or a shutdown runs before the process ends.
static CLEANUP: OnceLock<fn()> = OnceLock::new();
/// The hidden window that hears of a sign-out or a shutdown, once it exists.
static SESSION_WINDOW: AtomicUsize = AtomicUsize::new(0);

/// Microseconds since the hooks went in, on the clock that times the hooks' records.
pub fn micros() -> u64 {
    let elapsed = EPOCH.get_or_init(Instant::now).elapsed();
    u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX)
}

fn millis() -> u64 {
    (micros() / 1000).max(1)
}

fn request_stop() {
    STOP.store(true, Ordering::Relaxed);
    let _ = STOP_AT.compare_exchange(0, millis(), Ordering::Relaxed, Ordering::Relaxed);
}

/// Whether the hooks should let everything through, so a hung harness can't keep the
/// keyboard and mouse from working.
fn released() -> bool {
    let now = millis();
    let stop_at = STOP_AT.load(Ordering::Relaxed);
    OPENED.load(Ordering::Relaxed)
        || now > limit(HOOK_LIMIT)
        || (stop_at != 0 && now - stop_at > limit(STOP_GRACE))
}

fn limit(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Whether the harness may send a key or button event `down` at `now` milliseconds. Nothing
/// goes out once the hooks let input through, and no press goes out near that time.
fn may_inject(down: bool, now: u64, released: bool) -> bool {
    !released && (!down || now <= limit(PRESS_LIMIT))
}

/// Lets every event through the hooks at once, for an emergency cleanup.
pub fn open_hooks() {
    request_stop();
    OPENED.store(true, Ordering::Relaxed);
}

/// Notes that the run cleaned up, so a console close has nothing left to do.
pub fn mark_cleaned() {
    CLEANED.store(true, Ordering::Relaxed);
}

/// Waits up to `wait` for the run to clean up. Returns whether it did.
pub fn wait_cleaned(wait: Duration) -> bool {
    let start = Instant::now();
    while !CLEANED.load(Ordering::Relaxed) && start.elapsed() < wait {
        thread::sleep(Duration::from_millis(20));
    }
    CLEANED.load(Ordering::Relaxed)
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(Some(0)).collect()
}

fn last_error() -> u32 {
    // SAFETY: GetLastError only reads the calling thread's error value.
    unsafe { GetLastError() }
}

fn record(raw: Raw) {
    if let Ok(mut records) = RECORDS.lock() {
        records.push(raw);
    }
}

pub fn clear_records() {
    if let Ok(mut records) = RECORDS.lock() {
        records.clear();
    }
}

pub fn records() -> Vec<Raw> {
    RECORDS
        .lock()
        .map(|records| records.clone())
        .unwrap_or_default()
}

pub fn record_count() -> usize {
    RECORDS.lock().map_or(0, |records| records.len())
}

/// Whether the person at the keyboard pressed Esc, or the console asked the harness to stop.
pub fn stop_requested() -> bool {
    STOP.load(Ordering::Relaxed)
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 || released() {
        // SAFETY: passes the hook's own arguments on unchanged.
        return unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) };
    }
    // SAFETY: for a keyboard hook action, `lparam` points to a KBDLLHOOKSTRUCT.
    let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
    if info.dwExtraInfo == crate::check::FOCUS_TAG {
        // SAFETY: as above.
        return unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) };
    }
    let raw = Raw {
        input: Input::Key(u16::try_from(info.vkCode).unwrap_or_default()),
        down: info.flags & LLKHF_UP == 0,
        scan: info.scanCode,
        extra: info.dwExtraInfo,
        time: info.time,
        at: micros(),
    };
    let ours = matches!(
        raw.extra,
        crate::check::HARNESS_TAG | crate::check::PROGRAM_TAG | crate::check::REKEY_MARKER
    );
    if !ours && raw.down && info.vkCode == u32::from(keys::ESCAPE) {
        request_stop();
    }
    record(raw);
    if raw.extra == crate::check::REKEY_MARKER && PASS_SENT.load(Ordering::Relaxed) {
        // SAFETY: passes the hook's own arguments on unchanged.
        return unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) };
    }
    1
}

/// Lets the keys rekey sends reach Windows, for checking that its language switch works.
pub fn pass_sent_keys(on: bool) {
    PASS_SENT.store(on, Ordering::Relaxed);
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let message = u32::try_from(wparam).unwrap_or_default();
    let button = matches!(
        message,
        WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_RBUTTONDOWN
            | WM_RBUTTONUP
            | WM_MBUTTONDOWN
            | WM_MBUTTONUP
            | WM_XBUTTONDOWN
            | WM_XBUTTONUP
    );
    if code < 0 || !button || released() {
        // SAFETY: passes the hook's own arguments on unchanged.
        return unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) };
    }
    if matches!(message, WM_LBUTTONDOWN | WM_LBUTTONUP) {
        // SAFETY: for a mouse hook action, `lparam` points to an MSLLHOOKSTRUCT.
        let info = unsafe {
            &*(lparam as *const windows_sys::Win32::UI::WindowsAndMessaging::MSLLHOOKSTRUCT)
        };
        record(Raw {
            input: Input::Click,
            down: message == WM_LBUTTONDOWN,
            scan: 0,
            extra: info.dwExtraInfo,
            time: info.time,
            at: micros(),
        });
    }
    1
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: the default handler takes any window message.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// The hook thread with its two test windows. Dropping it removes the hooks.
#[derive(Debug)]
pub struct Harness {
    thread: u32,
    join: Option<JoinHandle<()>>,
    /// The window cases run in, and a second one to move focus to and back.
    windows: [usize; 2],
}

impl Harness {
    pub fn start() -> Result<Self, String> {
        let (sender, receiver) = mpsc::channel();
        let join = thread::spawn(move || hook_thread(&sender));
        match receiver.recv() {
            Ok(Ok((thread, windows))) => Ok(Self {
                thread,
                join: Some(join),
                windows,
            }),
            Ok(Err(error)) => {
                let _ = join.join();
                Err(error)
            }
            Err(_) => Err("the hook thread ended before it started".to_owned()),
        }
    }

    pub fn window(&self) -> usize {
        self.windows[0]
    }

    /// The input language of the test windows' thread.
    pub fn layout(&self) -> usize {
        // SAFETY: GetKeyboardLayout takes any thread id.
        unsafe { GetKeyboardLayout(self.thread) as usize }
    }

    pub fn other_window(&self) -> usize {
        self.windows[1]
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        // SAFETY: posting to a thread id has no memory effects; a dead thread just fails.
        unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

type Started = Result<(u32, [usize; 2]), String>;

fn hook_thread(sender: &mpsc::Sender<Started>) {
    millis();
    // SAFETY: a null name asks for this program's own module.
    let instance = unsafe { GetModuleHandleW(null()) };
    // SAFETY: the procedures live for the whole program, and `instance` is this module.
    let keyboard = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), instance, 0) };
    // SAFETY: as above.
    let mouse = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), instance, 0) };
    let windows = if keyboard.is_null() || mouse.is_null() {
        Err(format!(
            "couldn't install the recording hooks (error {})",
            last_error()
        ))
    } else {
        create_windows(instance)
    };
    let started = windows.as_ref().map(|windows| {
        // SAFETY: GetCurrentThreadId has no preconditions.
        (
            unsafe { GetCurrentThreadId() },
            windows.map(|hwnd| hwnd as usize),
        )
    });
    let ok = started.is_ok();
    let _ = sender.send(started.map_err(Clone::clone));
    if ok {
        let mut msg = MSG::default();
        // SAFETY: `msg` is a valid MSG for the loop to fill.
        while unsafe { GetMessageW(&raw mut msg, null_mut(), 0, 0) } > 0 {
            // SAFETY: `msg` came from GetMessageW.
            unsafe {
                TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
        }
    }
    if let Ok(windows) = windows {
        for hwnd in windows {
            // SAFETY: the windows belong to this thread.
            unsafe { DestroyWindow(hwnd) };
        }
    }
    for hook in [keyboard, mouse] {
        if !hook.is_null() {
            // SAFETY: the hook was installed by this thread.
            unsafe { UnhookWindowsHookEx(hook) };
        }
    }
}

fn create_windows(instance: HANDLE) -> Result<[HWND; 2], String> {
    let class = wide("rekey-e2e");
    let title = wide("rekey-e2e: hands off the keyboard (Esc stops)");
    let wndclass = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        ..WNDCLASSW::default()
    };
    // SAFETY: `wndclass` and the class name it points to outlive the call.
    if unsafe { RegisterClassW(&raw const wndclass) } == 0 {
        return Err(format!(
            "couldn't register the test window class (error {})",
            last_error()
        ));
    }
    let mut windows = [null_mut(); 2];
    for (index, x) in [(0, 40), (1, 480)] {
        // SAFETY: the class is registered and the strings outlive the call.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST,
                class.as_ptr(),
                title.as_ptr(),
                WS_CAPTION | WS_VISIBLE,
                x,
                40,
                420,
                90,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(format!(
                "couldn't create a test window (error {})",
                last_error()
            ));
        }
        // SAFETY: `hwnd` is a window this thread just created.
        unsafe { ShowWindow(hwnd, SW_SHOWNORMAL) };
        windows[index] = hwnd;
    }
    Ok(windows)
}

/// Moves the pointer to the middle of a test window and returns where it was, so an injected
/// click that slips past the hooks lands on the harness instead of another program.
pub fn park_cursor(window: usize) -> Option<(i32, i32)> {
    let mut was = POINT::default();
    let mut rect = RECT::default();
    // SAFETY: both calls fill structures owned here and fail harmlessly.
    unsafe {
        if GetCursorPos(&raw mut was) == 0 || GetWindowRect(window as HWND, &raw mut rect) == 0 {
            return None;
        }
        SetCursorPos(
            i32::midpoint(rect.left, rect.right),
            i32::midpoint(rect.top, rect.bottom),
        );
    }
    Some((was.x, was.y))
}

pub fn move_cursor((x, y): (i32, i32)) {
    // SAFETY: SetCursorPos takes any coordinates.
    unsafe { SetCursorPos(x, y) };
}

pub fn foreground() -> usize {
    // SAFETY: GetForegroundWindow has no preconditions.
    unsafe { GetForegroundWindow() as usize }
}

/// The program file name and window class of the window in front, for telling the person
/// what took focus.
pub fn foreground_program() -> String {
    let mut pid = 0;
    // SAFETY: the calls fail harmlessly on a missing window or process, and the process
    // handle is closed once.
    let path = unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &raw mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return format!("process {pid}");
        }
        let mut buffer = [0u16; 1024];
        let mut len = u32::try_from(buffer.len()).unwrap_or_default();
        let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &raw mut len);
        CloseHandle(process);
        if ok == 0 {
            return format!("process {pid}");
        }
        String::from_utf16_lossy(&buffer[..len as usize])
    };
    let mut class = [0u16; 256];
    // SAFETY: the buffer length passed matches the buffer.
    let len = unsafe { GetClassNameW(GetForegroundWindow(), class.as_mut_ptr(), 256) };
    let class = String::from_utf16_lossy(&class[..usize::try_from(len).unwrap_or_default()]);
    let program = path.rsplit('\\').next().unwrap_or_default();
    format!("{program} ({class})")
}

fn wait_for_foreground(hwnd: usize) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(500) {
        if foreground() == hwnd {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

/// Brings a test window to the front. Windows lets a program take the foreground only in some
/// cases, so this tries the plain call, then joining the input of the window in front, then
/// sending input first, which makes this program the last one to have done so.
pub fn bring_to_front(window: usize) -> bool {
    let hwnd = window as HWND;
    // SAFETY: SetForegroundWindow fails harmlessly on a bad handle.
    unsafe { SetForegroundWindow(hwnd) };
    if wait_for_foreground(window) {
        return true;
    }
    // SAFETY: the calls take any window handle and thread id and fail harmlessly.
    unsafe {
        let front = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        let me = GetCurrentThreadId();
        let attached = front != 0 && front != me && AttachThreadInput(me, front, 1) != 0;
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        if attached {
            AttachThreadInput(me, front, 0);
        }
    }
    if wait_for_foreground(window) {
        return true;
    }
    for down in [true, false] {
        let _ = send(&key_input(keys::DUMMY, down, crate::check::FOCUS_TAG));
    }
    // SAFETY: as above.
    unsafe { SetForegroundWindow(hwnd) };
    wait_for_foreground(window)
}

fn key_input(vk: u16, down: bool, tag: usize) -> INPUT {
    // SAFETY: MapVirtualKeyW only reads its arguments.
    let scan = unsafe { MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC) };
    let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
    if keys::is_extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: u16::try_from(scan).unwrap_or_default(),
                dwFlags: flags,
                time: 0,
                dwExtraInfo: tag,
            },
        },
    }
}

fn send(input: &INPUT) -> Result<(), String> {
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or_default();
    // SAFETY: one valid INPUT with its size.
    if unsafe { SendInput(1, input, size) } == 1 {
        Ok(())
    } else {
        Err(format!("SendInput failed (error {})", last_error()))
    }
}

const MODIFIERS: [u16; 8] = [
    keys::LWIN,
    keys::RWIN,
    keys::LCONTROL,
    keys::RCONTROL,
    keys::LSHIFT,
    keys::RSHIFT,
    keys::LMENU,
    keys::RMENU,
];

/// The modifiers Windows believes are held. With the hooks swallowing everything, any key here
/// got past them.
pub fn held_in_windows() -> Vec<u16> {
    MODIFIERS
        .into_iter()
        // SAFETY: GetAsyncKeyState only reads key state.
        .filter(|vk| unsafe { GetAsyncKeyState(i32::from(*vk)) } < 0)
        .collect()
}

/// Releases keys in Windows, marked as rekey's so a running rekey passes them unchanged.
pub fn release_in_windows(vks: &[u16]) {
    for vk in vks {
        let _ = send(&key_input(*vk, false, crate::check::REKEY_MARKER));
    }
}

/// Injects one step, tagged as typing or as another program's.
pub fn inject(step: Step) -> Result<(), String> {
    if !may_inject(step.down, millis(), released()) {
        request_stop();
        return Err(format!(
            "the run took over {} seconds, so it stopped before the hooks let keys through",
            PRESS_LIMIT.as_secs()
        ));
    }
    let tag = if step.program {
        crate::check::PROGRAM_TAG
    } else {
        crate::check::HARNESS_TAG
    };
    let input = match step.input {
        Input::Key(vk) => key_input(vk, step.down, tag),
        Input::Click => INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: if step.down {
                        MOUSEEVENTF_LEFTDOWN
                    } else {
                        MOUSEEVENTF_LEFTUP
                    },
                    time: 0,
                    dwExtraInfo: tag,
                },
            },
        },
    };
    send(&input)
}

/// Fails unless the default desktop takes input, which it doesn't while the screen is locked
/// or a UAC prompt is up.
pub fn check_desktop() -> Result<(), String> {
    // SAFETY: OpenInputDesktop returns null on failure.
    let desktop = unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS) };
    if desktop.is_null() {
        return Err("the screen is locked or the desktop isn't interactive".to_owned());
    }
    let mut name = [0u16; 64];
    let mut needed = 0;
    // SAFETY: the buffer length in bytes matches the buffer, and the handle is closed once.
    let ok = unsafe {
        let ok = GetUserObjectInformationW(
            desktop,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            u32::try_from(size_of_val(&name)).unwrap_or_default(),
            &raw mut needed,
        );
        CloseDesktop(desktop);
        ok != 0
    };
    let len = name
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(name.len());
    let name = String::from_utf16_lossy(&name[..len]);
    if ok && name.eq_ignore_ascii_case("Default") {
        Ok(())
    } else {
        Err(format!(
            "the input desktop is `{name}`: the screen is locked or a UAC prompt is up"
        ))
    }
}

pub fn is_elevated() -> bool {
    let mut token: HANDLE = null_mut();
    // SAFETY: the pseudo handle needs no closing, and `token` is closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) } == 0 {
        return false;
    }
    let mut elevation = TOKEN_ELEVATION::default();
    let mut len = 0;
    // SAFETY: the buffer is a TOKEN_ELEVATION and its size is passed.
    let ok = unsafe {
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut elevation).cast(),
            u32::try_from(size_of::<TOKEN_ELEVATION>()).unwrap_or_default(),
            &raw mut len,
        );
        CloseHandle(token);
        ok != 0
    };
    ok && elevation.TokenIsElevated != 0
}

/// A string value under `HKCU\Keyboard Layout\Toggle`.
pub fn toggle_value(name: &str) -> Option<String> {
    let key = wide(r"Keyboard Layout\Toggle");
    let name = wide(name);
    let mut buffer = [0u16; 16];
    let mut size = u32::try_from(size_of_val(&buffer)).unwrap_or_default();
    // SAFETY: the strings are null-terminated, and `size` holds the buffer's length in bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let units = (size as usize / 2).min(buffer.len());
    Some(
        String::from_utf16_lossy(&buffer[..units])
            .trim_end_matches('\0')
            .to_owned(),
    )
}

/// Sets or deletes a string value under `HKCU\Keyboard Layout\Toggle`.
pub fn set_toggle_value(name: &str, value: Option<&str>) -> Result<(), String> {
    let key = wide(r"Keyboard Layout\Toggle");
    let wide_name = wide(name);
    // SAFETY: the strings are null-terminated, and the data length in bytes matches `data`.
    let status = unsafe {
        match value {
            Some(value) => {
                let data = wide(value);
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    wide_name.as_ptr(),
                    REG_SZ,
                    data.as_ptr().cast(),
                    u32::try_from(data.len() * 2).unwrap_or_default(),
                )
            }
            None => match RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), wide_name.as_ptr()) {
                ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
                status => status,
            },
        }
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!(
            "couldn't write the `{name}` value (error {status})"
        ))
    }
}

/// Makes Windows read the input language hot key from the registry again.
pub fn reload_lang_toggle() {
    // SAFETY: this action takes no parameters.
    unsafe { SystemParametersInfoW(SPI_SETLANGTOGGLE, 0, null_mut(), 0) };
}

/// How many input languages and layouts the person has.
pub fn layout_count() -> usize {
    // SAFETY: a zero-length call only counts.
    usize::try_from(unsafe { GetKeyboardLayoutList(0, null_mut()) }).unwrap_or_default()
}

/// A job that kills the processes in it when the harness exits, even if it crashes.
#[derive(Debug)]
pub struct Job(HANDLE);

impl Job {
    pub fn new() -> Result<Self, String> {
        // SAFETY: null arguments ask for an unnamed job with default security.
        let job = unsafe { CreateJobObjectW(null(), null()) };
        if job.is_null() {
            return Err(format!(
                "couldn't create a job object (error {})",
                last_error()
            ));
        }
        let job = Self(job);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the buffer is the structure the information class names, with its size.
        let ok = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                u32::try_from(size_of_val(&limits)).unwrap_or_default(),
            )
        };
        if ok == 0 {
            return Err(format!(
                "couldn't set up the job object (error {})",
                last_error()
            ));
        }
        Ok(job)
    }

    pub fn assign(&self, child: &Child) -> Result<(), String> {
        // SAFETY: both handles stay open for the call.
        if unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle()) } == 0 {
            return Err(format!(
                "couldn't put rekey in the job object (error {})",
                last_error()
            ));
        }
        Ok(())
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: the handle is open and closed once. Closing it kills what's left in the job.
        unsafe { CloseHandle(self.0) };
    }
}

/// The visible top-level window of `class`, if there is one.
pub fn find_visible(class: &str) -> Option<usize> {
    let class = wide(class);
    // SAFETY: the class name is null-terminated and outlives the call.
    let hwnd = unsafe { FindWindowW(class.as_ptr(), null()) };
    // SAFETY: IsWindowVisible takes any handle.
    (!hwnd.is_null() && unsafe { IsWindowVisible(hwnd) } != 0).then_some(hwnd as usize)
}

pub fn post_close(window: usize) {
    // SAFETY: posting to any window has no memory effects.
    unsafe { PostMessageW(window as HWND, WM_CLOSE, 0, 0) };
}

/// `PrintWindow`'s flag for content drawn by `DirectComposition`, as `WebView2` draws, which
/// isn't in the bindings.
const PW_RENDERFULLCONTENT: u32 = 2;

/// Renders a window's client area, the part below the title bar, as width, height, and RGB
/// rows from the top. It asks the window to draw itself rather than copying the screen, which
/// would show whatever is behind a window that is still opening.
pub fn capture(window: usize) -> Result<(u32, u32, Vec<u8>), String> {
    let mut client = RECT::default();
    // SAFETY: fills a RECT owned here.
    if unsafe { GetClientRect(window as HWND, &raw mut client) } == 0 {
        return Err("the window has no size".to_owned());
    }
    let (width, height) = (client.right, client.bottom);
    let (Ok(w), Ok(h)) = (u32::try_from(width), u32::try_from(height)) else {
        return Err("the window has no size".to_owned());
    };
    if w == 0 || h == 0 {
        return Err("the window has no size".to_owned());
    }
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or_default();
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = -height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut core::ffi::c_void = null_mut();
    // SAFETY: every GDI object made here is released below, and the pixel buffer is read only
    // while its bitmap exists, within the size the header gives it.
    unsafe {
        let screen = GetDC(null_mut());
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateDIBSection(
            memory,
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut bits,
            null_mut(),
            0,
        );
        let mut result = Err("couldn't render the window".to_owned());
        if !bitmap.is_null() && !bits.is_null() {
            let old = SelectObject(memory, bitmap);
            if PrintWindow(window as HWND, memory, PW_CLIENTONLY | PW_RENDERFULLCONTENT) != 0 {
                let bgra =
                    std::slice::from_raw_parts(bits.cast::<u8>(), w as usize * h as usize * 4);
                let rgb = bgra
                    .chunks(4)
                    .flat_map(|px| [px[2], px[1], px[0]])
                    .collect();
                result = Ok((w, h, rgb));
            }
            SelectObject(memory, old);
            DeleteObject(bitmap);
        }
        DeleteDC(memory);
        ReleaseDC(null_mut(), screen);
        result
    }
}

/// Sends one of rekey's registered messages to the window of `class` and returns the reply.
pub fn send_registered(class: &str, message: &str, wparam: usize) -> Result<isize, String> {
    send_registered_within(class, message, wparam, Duration::from_secs(2))
}

/// [`send_registered`], giving up after `timeout`.
pub fn send_registered_within(
    class: &str,
    message: &str,
    wparam: usize,
    timeout: Duration,
) -> Result<isize, String> {
    let timeout = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
    let class = wide(class);
    let message = wide(message);
    // SAFETY: the strings are null-terminated and outlive the calls; a missing window or a
    // hung one fails the send after the timeout.
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), null());
        if hwnd.is_null() {
            return Err("rekey's window isn't there".to_owned());
        }
        let id = RegisterWindowMessageW(message.as_ptr());
        let mut reply = 0;
        let sent = SendMessageTimeoutW(
            hwnd,
            id,
            wparam,
            0,
            SMTO_ABORTIFHUNG,
            timeout,
            &raw mut reply,
        );
        if sent == 0 {
            return Err(format!("rekey didn't answer (error {})", last_error()));
        }
        Ok(isize::try_from(reply).unwrap_or_default())
    }
}

/// The window classes of every running rekey daemon, whatever its instance.
pub fn daemon_classes() -> Vec<String> {
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: `lparam` is the `Vec` `daemon_classes` passes, alive for the whole call.
        let classes = unsafe { &mut *(lparam as *mut Vec<String>) };
        let mut class = [0u16; 256];
        // SAFETY: the buffer holds 256 characters.
        let len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), 256) };
        let class = String::from_utf16_lossy(&class[..usize::try_from(len).unwrap_or_default()]);
        if class.starts_with(&rekey_core::ipc::daemon_class("")) {
            classes.push(class);
        }
        1
    }
    let mut classes: Vec<String> = Vec::new();
    // SAFETY: the callback only touches `classes`, which outlives the call.
    unsafe { EnumWindows(Some(collect), (&raw mut classes) as LPARAM) };
    classes
}

/// Asks a daemon to quit through its hidden window. Returns whether the window exists.
pub fn close_window(class: &str) -> bool {
    let class = wide(class);
    // SAFETY: the class name is null-terminated and outlives the call.
    let hwnd = unsafe { FindWindowW(class.as_ptr(), null()) };
    // SAFETY: posting to a found window has no memory effects.
    !hwnd.is_null() && unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } != 0
}

unsafe extern "system" fn on_console_ctrl(kind: u32) -> windows_sys::core::BOOL {
    request_stop();
    if !matches!(kind, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        // A closed console ends the process once this returns, 5 seconds at most.
        end_of_process();
    }
    1
}

/// Runs the cleanup once, before a closed console, a sign-out, or a shutdown ends the
/// process. A second caller waits for the first.
fn end_of_process() {
    request_stop();
    if ENDING.swap(true, Ordering::Relaxed) {
        wait_cleaned(Duration::from_secs(4));
    } else if let Some(cleanup) = CLEANUP.get() {
        cleanup();
    }
}

unsafe extern "system" fn session_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            // The session may end once this returns.
            if wparam != 0 {
                end_of_process();
            }
            0
        }
        // SAFETY: the default handler takes any window message.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Runs a hidden top-level window for the life of the process. Windows tells a console
/// program that loads user32.dll of a sign-out or a shutdown only through its windows, with
/// `WM_QUERYENDSESSION` and `WM_ENDSESSION`, never through the console handler.
fn session_window() {
    // Each run's own class, so nothing that looks for one run's window finds another's.
    let class = wide(format!("rekey-e2e-session-{}", std::process::id()));
    // SAFETY: a null name asks for this program's own module.
    let instance = unsafe { GetModuleHandleW(null()) };
    let wndclass = WNDCLASSW {
        lpfnWndProc: Some(session_proc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        ..WNDCLASSW::default()
    };
    // SAFETY: `wndclass` and the class name it points to outlive the calls; the window is
    // never shown, and its extended style is 0 as the console docs ask.
    let hwnd = unsafe {
        RegisterClassW(&raw const wndclass);
        CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        )
    };
    if hwnd.is_null() {
        eprintln!(
            "couldn't create the window that hears of a sign-out (error {})",
            last_error()
        );
        return;
    }
    SESSION_WINDOW.store(hwnd as usize, Ordering::Relaxed);
    let mut msg = MSG::default();
    // SAFETY: `msg` is a valid MSG for the loop to fill.
    while unsafe { GetMessageW(&raw mut msg, null_mut(), 0, 0) } > 0 {
        // SAFETY: `msg` came from GetMessageW.
        unsafe { DispatchMessageW(&raw const msg) };
    }
}

/// Turns Ctrl+C into a stop request, and runs `cleanup` before a closed console, a
/// sign-out, or a shutdown ends the process.
pub fn handle_console_stop(cleanup: fn()) {
    let _ = CLEANUP.set(cleanup);
    // SAFETY: the handler lives for the whole program.
    unsafe { SetConsoleCtrlHandler(Some(on_console_ctrl), 1) };
    let _ = thread::Builder::new()
        .name("session".into())
        .spawn(session_window);
}

/// Whether a daemon window of `class` exists.
pub fn window_exists(class: &str) -> bool {
    let class = wide(class);
    // SAFETY: the class name is null-terminated and outlives the call.
    !unsafe { FindWindowW(class.as_ptr(), null()) }.is_null()
}

/// A hidden window of `class` that answers every registered message after `delay`, for tests
/// of what the run sends other copies of Rekey. Returns how many messages it answered.
#[cfg(test)]
pub fn answering_window(class: &str, delay: Duration) -> &'static std::sync::atomic::AtomicUsize {
    use std::sync::atomic::AtomicUsize;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWLP_USERDATA, GetWindowLongPtrW, SetWindowLongPtrW,
    };

    struct Answer {
        delay: Duration,
        count: AtomicUsize,
    }

    unsafe extern "system" fn answer_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if (0xC000..=0xFFFF).contains(&msg) {
            // SAFETY: the window's user data is null or the leaked `Answer` below.
            let answer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Answer;
            // SAFETY: a leaked `Answer` lives for the whole program.
            if let Some(answer) = unsafe { answer.as_ref() } {
                thread::sleep(answer.delay);
                answer.count.fetch_add(1, Ordering::Relaxed);
                return 1;
            }
        }
        // SAFETY: the default handler takes any window message.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    let answer: &'static Answer = Box::leak(Box::new(Answer {
        delay,
        count: AtomicUsize::new(0),
    }));
    let class = wide(class);
    let (ready, made) = mpsc::channel();
    thread::spawn(move || {
        // SAFETY: a null name asks for this program's own module.
        let instance = unsafe { GetModuleHandleW(null()) };
        let wndclass = WNDCLASSW {
            lpfnWndProc: Some(answer_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..WNDCLASSW::default()
        };
        // SAFETY: `wndclass` and the class name outlive the calls, and the user data points
        // at a leaked `Answer`.
        unsafe {
            RegisterClassW(&raw const wndclass);
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, std::ptr::from_ref(answer) as isize);
        }
        let _ = ready.send(());
        let mut msg = MSG::default();
        // SAFETY: `msg` is a valid MSG for the loop to fill.
        while unsafe { GetMessageW(&raw mut msg, null_mut(), 0, 0) } > 0 {
            // SAFETY: `msg` came from GetMessageW.
            unsafe { DispatchMessageW(&raw const msg) };
        }
    });
    let _ = made.recv();
    &answer.count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presses_stop_before_the_hooks_let_keys_through() {
        let early = limit(PRESS_LIMIT);
        assert!(may_inject(true, early, false));
        assert!(
            !may_inject(true, early + 1, false),
            "no press near the limit"
        );
        assert!(
            may_inject(false, early + 1, false),
            "a release still goes out"
        );
        assert!(
            !may_inject(false, 0, true),
            "nothing once the hooks let input through"
        );
        assert!(PRESS_LIMIT < HOOK_LIMIT);
    }

    static SESSION_ENDED: AtomicBool = AtomicBool::new(false);

    #[test]
    fn a_sign_out_or_shutdown_runs_the_cleanup() {
        use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
        handle_console_stop(|| SESSION_ENDED.store(true, Ordering::Relaxed));
        // The window this process made, never a live run's.
        let start = Instant::now();
        let hwnd = loop {
            let hwnd = SESSION_WINDOW.load(Ordering::Relaxed) as HWND;
            if !hwnd.is_null() || start.elapsed() > Duration::from_secs(5) {
                break hwnd;
            }
            thread::sleep(Duration::from_millis(10));
        };
        assert!(!hwnd.is_null(), "the hidden window is there");
        let mut owner = 0;
        // SAFETY: `owner` outlives the call.
        unsafe { GetWindowThreadProcessId(hwnd, &raw mut owner) };
        assert_eq!(owner, std::process::id(), "it's this process's window");
        // SAFETY: SendMessageW waits for the window's thread to answer; no pointers.
        let agreed = unsafe { SendMessageW(hwnd, WM_QUERYENDSESSION, 0, 0) };
        assert_eq!(agreed, 1, "it lets the session end");
        // SAFETY: as above.
        unsafe { SendMessageW(hwnd, WM_ENDSESSION, 0, 0) };
        assert!(
            !SESSION_ENDED.load(Ordering::Relaxed),
            "a cancelled end changes nothing"
        );
        // SAFETY: as above.
        unsafe { SendMessageW(hwnd, WM_ENDSESSION, 1, 0) };
        assert!(
            SESSION_ENDED.load(Ordering::Relaxed),
            "the cleanup ran before it answered"
        );
    }
}
