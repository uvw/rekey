//! The daemon: a hidden window that owns the tray icon, answers the settings window, watches
//! the config file and the session, and runs the hook and worker threads.

#![allow(unsafe_code)]

use crate::hook::{HookThread, LAST_KEY_TICK, Request};
use crate::lang::Toggle;
use crate::log::{self, log};
use crate::tray::{Tray, WM_TRAY};
use crate::watchdog::{self, Watchdog};
use crate::worker::{FOCUS_ELEVATED, WM_GAME_CHANGED, Worker};
use crate::{crash, focus, unelevated, win};
use rekey_core::Config;
use rekey_core::ipc::{self, DaemonFlags, DaemonState};
use rekey_settings::autostart;
use std::cell::RefCell;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Child;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::time::SystemTime;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::{NIN_SELECT, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, ChangeWindowMessageFilterEx, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW,
    GetMessageW, GetWindowThreadProcessId, IsIconic, KillTimer, MF_CHECKED, MF_GRAYED,
    MF_SEPARATOR, MF_STRING, MSG, MSGFLT_ALLOW, PBT_APMRESUMEAUTOMATIC, PostMessageW,
    PostQuitMessage, RegisterClassExW, SPI_SETHIGHCONTRAST, SW_RESTORE, SW_SHOWNORMAL,
    SetForegroundWindow, SetTimer, ShowWindowAsync, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenuEx, TranslateMessage, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_ENDSESSION, WM_INPUT, WM_INPUT_DEVICE_CHANGE, WM_NULL, WM_POWERBROADCAST,
    WM_SETTINGCHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_EX_TOOLWINDOW,
    WTS_SESSION_UNLOCK,
};

const CONFIG_TIMER: usize = 1;
const CONFIG_INTERVAL_MS: u32 = 2000;
/// `NIN_SELECT` with `NINF_KEY`: the icon was chosen with the keyboard.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const DRY_COMMANDS_VAR: &str = "REKEY_DRY_COMMANDS";

const MENU_PAUSE: usize = 1;
const MENU_SETTINGS: usize = 2;
const MENU_CONFIG: usize = 3;
const MENU_AUTOSTART: usize = 4;
const MENU_QUIT: usize = 5;

/// The registered messages rekey's processes send each other.
struct Messages {
    state: u32,
    flags: u32,
    pause: u32,
    open_settings: u32,
    taskbar_created: u32,
}

static MESSAGES: OnceLock<Messages> = OnceLock::new();

fn messages() -> &'static Messages {
    MESSAGES.get_or_init(|| Messages {
        state: win::register_message(ipc::MSG_STATE),
        flags: win::register_message(ipc::MSG_FLAGS),
        pause: win::register_message(ipc::MSG_PAUSE),
        open_settings: win::register_message(ipc::MSG_OPEN_SETTINGS),
        taskbar_created: win::register_message("TaskbarCreated"),
    })
}

struct Daemon {
    hwnd: HWND,
    hook: Option<HookThread>,
    worker: Option<Worker>,
    tray: Tray,
    watchdog: Watchdog,
    /// Whether creating the config file failed already, so it's logged once.
    create_failed: bool,
    paused: bool,
    game: bool,
    config: Config,
    /// The modified time of the config last loaded, or last reported as broken.
    config_time: Option<SystemTime>,
    lang: Toggle,
    flags: DaemonFlags,
    settings: Option<Settings>,
}

/// The settings window's process, started directly or, from an elevated rekey, at normal
/// integrity.
#[derive(Debug)]
enum Settings {
    Child(Child),
    Unelevated(unelevated::Owned),
}

impl Settings {
    fn running(&mut self) -> bool {
        match self {
            Self::Child(child) => matches!(child.try_wait(), Ok(None)),
            Self::Unelevated(process) => process.running(),
        }
    }
}

thread_local! {
    static DAEMON: RefCell<Option<Daemon>> = const { RefCell::new(None) };
}

/// Runs `f` on the daemon. Never call anything inside `f` that can send this window a
/// message, such as a menu or `DestroyWindow`, or the nested call finds the daemon borrowed.
fn with_daemon<R>(f: impl FnOnce(&mut Daemon) -> R) -> Option<R> {
    DAEMON.with(|daemon| daemon.try_borrow_mut().ok()?.as_mut().map(f))
}

impl Daemon {
    fn state(&self) -> DaemonState {
        if self.paused {
            DaemonState::Paused
        } else if self.game {
            DaemonState::PausedForGame
        } else {
            DaemonState::Running
        }
    }

    fn send(&self, request: Request) {
        if let Some(hook) = &self.hook {
            hook.send(request);
        }
    }

    fn set_paused(&mut self, paused: bool) {
        if paused == self.paused {
            return;
        }
        self.paused = paused;
        self.send(Request::Pause(paused));
        self.tray.update(self.state());
        log!("{}", if paused { "paused" } else { "resumed" });
    }

    fn set_game(&mut self, game: bool) {
        self.game = game;
        self.tray.update(self.state());
    }

    /// Rereads the config file when its modified time changes. A file that doesn't parse
    /// keeps the last good config.
    fn check_config(&mut self) {
        let path = ipc::config_file();
        let modified = match fs::metadata(&path).and_then(|meta| meta.modified()) {
            Ok(modified) => modified,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                match write_default_config(&path) {
                    Ok(()) => self.create_failed = false,
                    Err(error) if !self.create_failed => {
                        self.create_failed = true;
                        log::error("creating the config file", &error);
                    }
                    Err(_) => {}
                }
                return;
            }
            Err(error) => {
                log::error("reading the config file", &error);
                return;
            }
        };
        if self.config_time != Some(modified) {
            self.config_time = Some(modified);
            match fs::read_to_string(&path)
                .map_err(|error| error.to_string())
                .and_then(|text| Config::parse(&text).map_err(|error| error.to_string()))
            {
                Ok(config) => {
                    if config.groups != self.config.groups {
                        self.send(Request::Groups(config.groups));
                    }
                    if config.games != self.config.games
                        && let Some(worker) = &self.worker
                    {
                        worker.set_games(config.games.clone());
                    }
                    self.config = config;
                    log!("config reloaded");
                }
                Err(error) => log!("error: {}; keeping the last good config", one_line(&error)),
            }
        }
        let lang = Toggle::read();
        if lang != self.lang {
            self.lang = lang;
            self.send(Request::Lang(lang));
        }
    }

    /// Raw input saw a key. Schedules a check when the hook seems to have missed it.
    fn raw_key(&mut self) {
        // SAFETY: GetTickCount64 takes no arguments.
        let now = unsafe { GetTickCount64() };
        let hook_last = LAST_KEY_TICK.load(Ordering::Relaxed);
        if self
            .watchdog
            .raw_key(now, hook_last, FOCUS_ELEVATED.load(Ordering::Relaxed))
        {
            // SAFETY: a one-shot timer on rekey's own window.
            unsafe { SetTimer(self.hwnd, watchdog::TIMER, watchdog::CHECK_DELAY_MS, None) };
        }
    }

    fn check_hook(&mut self) {
        let hook_last = LAST_KEY_TICK.load(Ordering::Relaxed);
        if self
            .watchdog
            .check(hook_last, FOCUS_ELEVATED.load(Ordering::Relaxed))
        {
            log!("error: the keyboard hook stopped seeing keys; installing it again");
            self.send(Request::Reinstall);
        }
    }

    /// Starts `rekey.exe settings`, or brings the running settings window to the front.
    fn open_settings(&mut self) {
        if let Some(settings) = &mut self.settings
            && settings.running()
        {
            focus_window(&ipc::settings_class(&ipc::instance()));
            return;
        }
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(error) => return log::error("finding rekey.exe", &error),
        };
        if self.flags.elevated {
            match unelevated::spawn(&exe, "settings") {
                Ok(process) => {
                    self.settings = Some(Settings::Unelevated(process));
                    return;
                }
                Err(error) => log::error("starting the settings window unelevated", &error),
            }
        }
        match std::process::Command::new(exe).arg("settings").spawn() {
            Ok(child) => {
                // SAFETY: AllowSetForegroundWindow only takes a process id.
                unsafe { AllowSetForegroundWindow(child.id()) };
                self.settings = Some(Settings::Child(child));
            }
            Err(error) => log::error("starting the settings window", &error),
        }
    }

    /// Releases injected keys, stops the threads, and removes the tray icon.
    fn shut_down(&mut self) {
        if let Some(hook) = self.hook.take() {
            hook.stop();
        }
        if let Some(worker) = self.worker.take() {
            worker.stop();
        }
        self.tray.remove();
        // SAFETY: undoes the registration made at start; failing is harmless.
        unsafe {
            KillTimer(self.hwnd, CONFIG_TIMER);
            WTSUnRegisterSessionNotification(self.hwnd);
        }
    }
}

/// The first and last lines of a TOML error, which name the place and the problem, without
/// the source excerpt between them.
fn one_line(error: &str) -> String {
    let mut lines = error.lines().map(str::trim).filter(|line| !line.is_empty());
    let first = lines.next().unwrap_or_default();
    match lines.next_back() {
        Some(last) => format!("{first}: {last}"),
        None => first.to_owned(),
    }
}

fn write_default_config(path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    fs::write(path, Config::default().to_toml())?;
    log!("created {}", path.display());
    Ok(())
}

/// Loads the config at start, creating the file with the defaults on first run.
fn load_config() -> (Config, Option<SystemTime>) {
    let path = ipc::config_file();
    if !path.exists()
        && let Err(error) = write_default_config(&path)
    {
        log::error("creating the config file", &error);
    }
    let modified = fs::metadata(&path).and_then(|meta| meta.modified()).ok();
    match fs::read_to_string(&path) {
        Ok(text) => match Config::parse(&text) {
            Ok(config) => (config, modified),
            Err(error) => {
                log!(
                    "error: {}; using the defaults",
                    one_line(&error.to_string())
                );
                (Config::default(), modified)
            }
        },
        Err(error) => {
            log::error("reading the config file", &error);
            (Config::default(), None)
        }
    }
}

fn focus_window(class: &str) {
    let class = win::wide(class);
    // SAFETY: the class name is null-terminated; the calls fail harmlessly on a stale window.
    unsafe {
        let window = FindWindowW(class.as_ptr(), std::ptr::null());
        if window.is_null() {
            return;
        }
        if IsIconic(window) != 0 {
            ShowWindowAsync(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
    }
}

fn open_config_file() {
    let path = win::wide(ipc::config_file());
    let open = win::wide("open");
    // SAFETY: every string is null-terminated and outlives the calls.
    unsafe {
        let result = ShellExecuteW(
            std::ptr::null_mut(),
            open.as_ptr(),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        // A .toml file often has no program set to open it, so fall back to Notepad.
        if result as isize <= 32 {
            let notepad = win::wide("notepad.exe");
            ShellExecuteW(
                std::ptr::null_mut(),
                open.as_ptr(),
                notepad.as_ptr(),
                path.as_ptr(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

fn show_menu(hwnd: HWND, x: i32, y: i32) {
    let Some(paused) = with_daemon(|daemon| daemon.paused) else {
        return;
    };
    let at_startup = autostart::is_enabled();
    let check = |on: bool| {
        if on {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        }
    };
    let items = [
        (MF_STRING | MF_GRAYED, 0, "Rekey"),
        (MF_SEPARATOR, 0, ""),
        (check(paused), MENU_PAUSE, "Pause"),
        (MF_STRING, MENU_SETTINGS, "Settings"),
        (MF_STRING, MENU_CONFIG, "Open config file"),
        (check(at_startup), MENU_AUTOSTART, "Start with Windows"),
        (MF_SEPARATOR, 0, ""),
        (MF_STRING, MENU_QUIT, "Quit"),
    ];
    // SAFETY: the menu is created, shown, and destroyed here, and the label strings outlive
    // AppendMenuW, which copies them.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        for (flags, id, label) in items {
            let label = win::wide(label);
            AppendMenuW(menu, flags, id, label.as_ptr());
        }
        // A tray menu only closes on a click elsewhere when its window is in the foreground.
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenuEx(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            x,
            y,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        usize::try_from(chosen).unwrap_or(0)
    };
    match chosen {
        MENU_PAUSE => {
            with_daemon(|daemon| daemon.set_paused(!daemon.paused));
        }
        MENU_SETTINGS => {
            with_daemon(Daemon::open_settings);
        }
        MENU_CONFIG => open_config_file(),
        MENU_AUTOSTART => {
            if let Err(error) = autostart::set_enabled(!at_startup) {
                log::error("changing Start with Windows", &error);
            }
        }
        MENU_QUIT => quit(hwnd),
        _ => {}
    }
}

fn quit(hwnd: HWND) {
    with_daemon(Daemon::shut_down);
    // SAFETY: destroys rekey's own window; WM_DESTROY then ends the message loop.
    unsafe { DestroyWindow(hwnd) };
}

fn pause_request(wparam: WPARAM) -> LRESULT {
    with_daemon(|daemon| {
        match wparam {
            0 => daemon.set_paused(false),
            1 => daemon.set_paused(true),
            2 => daemon.set_paused(!daemon.paused),
            _ => {}
        }
        daemon.state() as LRESULT
    })
    .unwrap_or(0)
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let messages = messages();
    match msg {
        WM_TIMER if wparam == CONFIG_TIMER => {
            with_daemon(Daemon::check_config);
        }
        WM_TIMER if wparam == watchdog::TIMER => {
            // SAFETY: stops the one-shot check timer on rekey's own window.
            unsafe { KillTimer(hwnd, watchdog::TIMER) };
            with_daemon(Daemon::check_hook);
        }
        WM_INPUT => {
            with_daemon(Daemon::raw_key);
            // SAFETY: raw input needs the default handling to free its data.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        WM_INPUT_DEVICE_CHANGE => {
            with_daemon(|daemon| {
                // SAFETY: GetTickCount64 takes no arguments.
                if daemon.watchdog.device_changed(unsafe { GetTickCount64() }) {
                    log!("keyboard connected or removed: keys reset");
                    daemon.send(Request::Reset);
                }
            });
        }
        WM_POWERBROADCAST => {
            if wparam == PBT_APMRESUMEAUTOMATIC as usize {
                log!("resumed from sleep: keys reset");
                with_daemon(|daemon| daemon.send(Request::Reset));
            }
            return 1;
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            with_daemon(|daemon| daemon.tray.redraw(daemon.state()));
            // SAFETY: the default handling for these broadcasts.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        WM_GAME_CHANGED => {
            with_daemon(|daemon| daemon.set_game(wparam != 0));
        }
        WM_TRAY => match win::low_word(lparam) {
            NIN_SELECT | NIN_KEYSELECT => {
                with_daemon(Daemon::open_settings);
            }
            WM_CONTEXTMENU => {
                let (x, y) = win::point_from(wparam);
                show_menu(hwnd, x, y);
            }
            _ => {}
        },
        WM_WTSSESSION_CHANGE => {
            if wparam == WTS_SESSION_UNLOCK as usize {
                with_daemon(|daemon| daemon.send(Request::Reset));
            }
        }
        WM_SETTINGCHANGE => {
            if wparam == SPI_SETHIGHCONTRAST as usize || is_color_change(lparam) {
                with_daemon(|daemon| daemon.tray.redraw(daemon.state()));
            }
        }
        WM_CLOSE => quit(hwnd),
        WM_ENDSESSION => {
            if wparam != 0 {
                with_daemon(Daemon::shut_down);
                log!("stopped: Windows is shutting down");
                log::flush();
            }
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
        }
        _ if msg == messages.state => {
            return with_daemon(|daemon| daemon.state() as LRESULT).unwrap_or(0);
        }
        _ if msg == messages.flags => {
            return with_daemon(|daemon| daemon.flags.to_reply()).unwrap_or(0);
        }
        _ if msg == messages.pause => return pause_request(wparam),
        _ if msg == messages.open_settings => {
            with_daemon(Daemon::open_settings);
        }
        _ if msg == messages.taskbar_created => {
            with_daemon(|daemon| daemon.tray.add(daemon.state()));
        }
        // SAFETY: the default handling for every other message.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    0
}

/// Whether a `WM_SETTINGCHANGE` is the light or dark theme switching.
fn is_color_change(lparam: LPARAM) -> bool {
    if lparam == 0 {
        return false;
    }
    let expected: Vec<u16> = "ImmersiveColorSet".encode_utf16().collect();
    // SAFETY: for WM_SETTINGCHANGE a non-null `lParam` points to a null-terminated string,
    // and the read stops at its terminator or after the expected length.
    let actual = unsafe {
        let text = lparam as *const u16;
        let mut len = 0;
        while len <= expected.len() && *text.add(len) != 0 {
            len += 1;
        }
        std::slice::from_raw_parts(text, len)
    };
    actual == expected.as_slice()
}

/// Asks the daemon that already runs to open settings.
fn signal_running_daemon(class: &str) {
    let class = win::wide(class);
    // SAFETY: the class name is null-terminated; posting to a stale window fails harmlessly.
    unsafe {
        let window = FindWindowW(class.as_ptr(), std::ptr::null());
        if window.is_null() {
            return;
        }
        // This process was just started by the user, so it may hand the foreground on.
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, &raw mut pid);
        AllowSetForegroundWindow(pid);
        PostMessageW(window, messages().open_settings, 0, 0);
    }
}

/// Holds the daemon's single-instance mutex for the life of the process.
struct Mutex(HANDLE);

impl Drop for Mutex {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW.
        unsafe { CloseHandle(self.0) };
    }
}

fn create_window(class: &str) -> Result<HWND, String> {
    let class = win::wide(class);
    // SAFETY: the class is registered with a valid window procedure, and the strings outlive
    // both calls.
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0);
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = module;
        wc.lpszClassName = class.as_ptr();
        if RegisterClassExW(&raw const wc) == 0 {
            return Err(format!(
                "couldn't register the window class: code {}",
                win::last_error()
            ));
        }
        // A hidden top-level window rather than a message-only one: only top-level windows
        // receive the TaskbarCreated broadcast and can be found with FindWindowW.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err(format!(
                "couldn't create the daemon window: code {}",
                win::last_error()
            ));
        }
        Ok(hwnd)
    }
}

/// Logs a start failure and tells the user, since a tray app that never appears says nothing.
fn fail(error: &str) -> i32 {
    log!("error: {error}");
    log::flush();
    win::show_error(&format!("Rekey couldn't start: {error}"));
    1
}

/// Lets Explorer's tray messages and the settings window's requests reach an elevated
/// rekey, which UIPI blocks from normal-integrity programs by default.
fn allow_messages(hwnd: HWND) {
    let messages = messages();
    for message in [
        messages.taskbar_created,
        WM_TRAY,
        messages.state,
        messages.flags,
        messages.pause,
        messages.open_settings,
    ] {
        // SAFETY: changes the message filter of rekey's own window.
        unsafe { ChangeWindowMessageFilterEx(hwnd, message, MSGFLT_ALLOW, std::ptr::null_mut()) };
    }
}

pub fn run() -> i32 {
    let instance = ipc::instance();
    let mutex_name = win::wide(ipc::daemon_mutex(&instance));
    // SAFETY: the name is null-terminated.
    let mutex = Mutex(unsafe { CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr()) });
    if mutex.0.is_null() {
        return 1;
    }
    if win::last_error() == ERROR_ALREADY_EXISTS {
        signal_running_daemon(&ipc::daemon_class(&instance));
        return 0;
    }

    log::init(ipc::log_file());
    crash::install();
    log!(
        "rekey {} started, instance {instance}",
        env!("CARGO_PKG_VERSION")
    );
    let trace = ipc::trace_enabled();
    if trace {
        log!("warning: REKEY_TRACE=1 writes every key to this log");
    }
    win::opt_out_of_power_throttling();
    let admin = focus::self_elevated();
    if admin {
        log!("running as administrator");
    }

    let hwnd = match create_window(&ipc::daemon_class(&instance)) {
        Ok(hwnd) => hwnd,
        Err(error) => return fail(&error),
    };
    let (config, config_time) = load_config();
    let lang = Toggle::read();
    let dry_run = std::env::var(DRY_COMMANDS_VAR).is_ok_and(|value| value == "1");
    if dry_run {
        log!("commands are logged only: {DRY_COMMANDS_VAR}=1");
    }
    let hook = match HookThread::start(config.groups, lang, trace) {
        Ok(hook) => hook,
        Err(error) => return fail(&error),
    };
    let worker = match Worker::start(config.games.clone(), hook.sender(), hwnd, dry_run, trace) {
        Ok(worker) => worker,
        Err(error) => {
            hook.stop();
            return fail(&error);
        }
    };
    hook.send(Request::Worker(worker.thread_id()));
    // SAFETY: GetTickCount64 takes no arguments.
    let now = unsafe { GetTickCount64() };
    let daemon = Daemon {
        hwnd,
        hook: Some(hook),
        worker: Some(worker),
        tray: Tray::new(hwnd, admin, trace),
        watchdog: Watchdog::new(now),
        create_failed: false,
        paused: false,
        game: false,
        config,
        config_time,
        lang,
        flags: DaemonFlags {
            tracing: trace,
            elevated: admin,
        },
        settings: None,
    };
    if admin {
        allow_messages(hwnd);
    }
    daemon.tray.add(daemon.state());
    DAEMON.with(|slot| *slot.borrow_mut() = Some(daemon));
    // SAFETY: registers rekey's own window for timer ticks and session changes.
    unsafe {
        SetTimer(hwnd, CONFIG_TIMER, CONFIG_INTERVAL_MS, None);
        if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) == 0 {
            log!(
                "error: couldn't watch for unlocks: code {}",
                win::last_error()
            );
        }
    }
    if !watchdog::register(hwnd) {
        log!(
            "error: couldn't watch raw keyboard input: code {}",
            win::last_error()
        );
    }

    // SAFETY: MSG is plain data, and all zeros is a valid value.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: the standard message loop on the window's own thread.
    unsafe {
        while GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }
    DAEMON.with(|slot| slot.borrow_mut().take());
    drop(mutex);
    log!("stopped");
    log::flush();
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_errors_fit_one_line() {
        let error = Config::parse("[groups\n").unwrap_err().to_string();
        let line = one_line(&error);
        assert!(!line.contains('\n'), "{line}");
        assert!(
            line.contains("line 1") && line.contains("expected"),
            "{line}"
        );
        assert_eq!(one_line("plain"), "plain");
    }
}
