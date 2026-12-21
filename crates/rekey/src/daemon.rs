//! The daemon: a hidden window that owns the tray icon, answers the settings window, watches
//! the config file and the session, and runs the hook and worker threads.

#![allow(unsafe_code)]

use crate::diag::{self, Event, ResetCause};
use crate::hook::{HookThread, LAST_KEY_TICK, Request};
use crate::lang::Toggle;
use crate::log::{self, log};
use crate::tray::{Tray, WM_TRAY};
use crate::unelevate::{self, Elevation};
use crate::watchdog::{self, Watchdog};
use crate::worker::{FOCUS_ELEVATED, WM_EXCLUDED_CHANGED, Worker};
use crate::{crash, launcher, update, win};
use rekey_core::ipc::{self, DaemonFlags, DaemonState};
use rekey_core::{Config, Sources};
use rekey_settings::autostart;
use rekey_settings::i18n::Catalog;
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
use windows_sys::Win32::System::Recovery::{
    RESTART_NO_CRASH, RESTART_NO_HANG, RESTART_NO_REBOOT, RegisterApplicationRestart,
};
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::{NIN_SELECT, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW,
    GetWindowThreadProcessId, IsIconic, KillTimer, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING,
    MSG, PBT_APMRESUMEAUTOMATIC, PostMessageW, PostQuitMessage, RegisterClassExW,
    SPI_SETHIGHCONTRAST, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, SetTimer, ShowWindowAsync,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, TranslateMessage, WM_CLOSE, WM_CONTEXTMENU,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_INPUT, WM_INPUT_DEVICE_CHANGE,
    WM_NULL, WM_POWERBROADCAST, WM_SETTINGCHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSEXW,
    WS_EX_TOOLWINDOW, WTS_SESSION_UNLOCK,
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
const MENU_UPDATE: usize = 6;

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
    excluded: bool,
    config: Config,
    /// The tray menu's and message boxes' language, from the config.
    catalog: Catalog,
    /// The modified time of the config last loaded, or last reported as broken.
    config_time: Option<SystemTime>,
    lang: Toggle,
    launcher: launcher::Watch,
    flags: DaemonFlags,
    /// The settings window's process, while it may still run.
    settings: Option<Child>,
    update: update::Watch,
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
        } else if self.excluded {
            DaemonState::PausedForExclusion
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

    fn set_excluded(&mut self, excluded: bool) {
        self.excluded = excluded;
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
                    let groups_changed = config.groups != self.config.groups;
                    let exclusions_changed = config.exclusions != self.config.exclusions;
                    if groups_changed {
                        self.send(Request::Groups(config.groups));
                    }
                    if config.input != self.config.input {
                        self.send(Request::RemapOtherPrograms(
                            config.input.remap_other_programs,
                        ));
                    }
                    if exclusions_changed && let Some(worker) = &self.worker {
                        worker.set_exclusions(config.exclusions.clone());
                    }
                    if config.logging.diagnostics != self.config.logging.diagnostics {
                        self.send(Request::Diagnostics(config.logging.diagnostics));
                    }
                    diag::set(config.logging.diagnostics);
                    // Rebuilt on every reload, since `system` follows a Windows setting
                    // that can change while Rekey runs.
                    self.catalog = Catalog::new(&config.ui.language);
                    self.tray.set_catalog(self.catalog.clone());
                    self.tray.update(self.state());
                    self.config = config;
                    log!("config reloaded");
                    diag::note(&Event::ConfigReloaded {
                        groups_changed,
                        exclusions_changed,
                    });
                }
                Err(error) => log!("error: {}; keeping the last good config", one_line(&error)),
            }
        }
        let lang = Toggle::read();
        if lang != self.lang {
            self.lang = lang;
            self.send(Request::Lang(lang));
        }
        self.check_launcher();
        if self.update.poll() {
            self.tray.set_update(self.update.available());
            self.tray.update(self.state());
        }
    }

    /// Points Cmd+Space at the launcher the config and `PowerToys` call for.
    fn check_launcher(&mut self) {
        // SAFETY: GetTickCount64 takes no arguments.
        let now = unsafe { GetTickCount64() };
        if let Some(chord) = self.launcher.poll(self.config.launcher, now) {
            self.send(Request::CmdSpace(chord));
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
        let missed = self
            .watchdog
            .check(hook_last, FOCUS_ELEVATED.load(Ordering::Relaxed));
        diag::note(&Event::WatchdogCheck { missed });
        if missed {
            log!("error: the keyboard hook stopped seeing keys; installing it again");
            self.send(Request::Reinstall);
        }
    }

    /// Starts `rekey.exe settings`, or brings the running settings window to the front.
    /// `welcome` shows the first-run banner.
    fn open_settings(&mut self, welcome: bool) {
        if let Some(child) = &mut self.settings
            && matches!(child.try_wait(), Ok(None))
        {
            focus_window(&ipc::settings_class(&ipc::instance()));
            return;
        }
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(error) => {
                log::error("finding rekey.exe", &error);
                return;
            }
        };
        let mut command = std::process::Command::new(exe);
        command.arg("settings");
        if welcome {
            command.arg(WELCOME_ARG);
        }
        match command.spawn() {
            Ok(child) => {
                // SAFETY: AllowSetForegroundWindow only takes a process id.
                unsafe { AllowSetForegroundWindow(child.id()) };
                self.settings = Some(child);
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
            KillTimer(self.hwnd, update::TIMER);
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

fn open_settings() {
    with_daemon(|daemon| daemon.open_settings(false));
}

/// The settings argument that shows the first-run banner.
pub const WELCOME_ARG: &str = "--welcome";

/// Whether this start is Rekey's first, which opens settings with a welcome. Only the
/// default instance counts, so test and development copies never open it.
fn first_run(instance: &str, config_existed: bool) -> bool {
    instance == "default" && !config_existed
}

/// Decides whether to welcome the user, before the config is created.
fn check_first_run(instance: &str) -> bool {
    let first = first_run(instance, ipc::config_file().exists());
    if first {
        log!("first run: opening settings");
    }
    first
}

/// Marks a data folder whose user has seen the warning about running as administrator.
const ELEVATED_MARKER: &str = "elevated-warned";

/// Logs that Rekey runs as administrator, which it does only when its token has no
/// standard-user token linked, as with UAC off, and says so once for each data folder. The
/// message box waits on a thread of its own.
fn warn_if_elevated(catalog: &Catalog) {
    if unelevate::elevation() != Elevation::Only {
        return;
    }
    log!(
        "warning: running as administrator because Windows gave rekey no standard-user token to \
         switch to, as with UAC off; the keyboard hook and the settings window have \
         administrator rights"
    );
    if first_warning(&ipc::config_dir()) {
        let text = catalog.t("warning.runsElevated");
        let _ = std::thread::Builder::new()
            .name("elevated warning".into())
            .spawn(move || win::show_warning(&text));
    }
}

/// Whether the folder `dir` has no warning marker yet. Leaves one, so the next start
/// stays quiet.
fn first_warning(dir: &Path) -> bool {
    let marker = dir.join(ELEVATED_MARKER);
    if marker.exists() {
        return false;
    }
    let _ = fs::create_dir_all(dir);
    let _ = fs::write(&marker, "");
    true
}

fn write_default_config(path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    fs::write(path, Config::default().to_toml())?;
    log!("created {}", path.display());
    Ok(())
}

/// The language the config file asks for, for messages shown before or without a daemon.
pub fn saved_catalog() -> Catalog {
    let language = fs::read_to_string(ipc::config_file())
        .ok()
        .and_then(|text| Config::parse(&text).ok())
        .map_or_else(|| "system".to_owned(), |config| config.ui.language);
    Catalog::new(&language)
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
    let path = win::wide(autostart::package::shared_path(&ipc::config_file()));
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
    let Some((paused, update, catalog)) = with_daemon(|daemon| {
        (
            daemon.paused,
            daemon.update.menu_label(),
            daemon.catalog.clone(),
        )
    }) else {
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
    let mut items = vec![(MF_STRING | MF_GRAYED, 0, "Rekey".to_owned())];
    if let Some(label) = update {
        items.push((MF_STRING, MENU_UPDATE, catalog.text(&label)));
    }
    items.extend([
        (MF_SEPARATOR, 0, String::new()),
        (check(paused), MENU_PAUSE, catalog.t("tray.pause")),
        (MF_STRING, MENU_SETTINGS, catalog.t("tray.settings")),
        (MF_STRING, MENU_CONFIG, catalog.t("tray.openConfig")),
        (
            check(at_startup),
            MENU_AUTOSTART,
            catalog.t("tray.startWithWindows"),
        ),
        (MF_SEPARATOR, 0, String::new()),
        (MF_STRING, MENU_QUIT, catalog.t("tray.quit")),
    ]);
    // SAFETY: the menu is created, shown, and destroyed here, and the label strings outlive
    // AppendMenuW, which copies them.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        for (flags, id, label) in items {
            let label = win::wide(&label);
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
            open_settings();
        }
        MENU_CONFIG => open_config_file(),
        MENU_AUTOSTART => {
            if let Err(error) = autostart::set_enabled(!at_startup) {
                log::error("changing Start with Windows", &error);
            }
        }
        MENU_QUIT => quit(hwnd),
        MENU_UPDATE => {
            // A package manager updates its copy, so settings shows its command instead.
            if with_daemon(|daemon| daemon.update.manager())
                .flatten()
                .is_some()
            {
                open_settings();
            } else {
                with_daemon(|daemon| daemon.update.act());
            }
        }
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
        WM_TIMER if wparam == update::TIMER => {
            with_daemon(|daemon| daemon.update.tick(daemon.config.updates));
        }
        WM_TIMER if wparam == CONFIG_TIMER => {
            with_daemon(Daemon::check_config);
        }
        launcher::WM_LAUNCHER_EXITED => {
            with_daemon(Daemon::check_launcher);
        }
        WM_TIMER if wparam == watchdog::TIMER => {
            // SAFETY: stops the one-shot check timer on rekey's own window.
            unsafe { KillTimer(hwnd, watchdog::TIMER) };
            with_daemon(Daemon::check_hook);
        }
        WM_INPUT => {
            watchdog::note_raw(lparam);
            with_daemon(Daemon::raw_key);
            // SAFETY: raw input needs the default handling to free its data.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        WM_INPUT_DEVICE_CHANGE => {
            with_daemon(|daemon| {
                // SAFETY: GetTickCount64 takes no arguments.
                if daemon.watchdog.device_changed(unsafe { GetTickCount64() }) {
                    daemon.send(Request::Reset(ResetCause::DeviceChange));
                }
            });
        }
        WM_POWERBROADCAST => {
            if wparam == PBT_APMRESUMEAUTOMATIC as usize {
                with_daemon(|daemon| daemon.send(Request::Reset(ResetCause::Resume)));
            }
            return 1;
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            with_daemon(|daemon| daemon.tray.redraw(daemon.state()));
            // SAFETY: the default handling for these broadcasts.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        WM_EXCLUDED_CHANGED => {
            with_daemon(|daemon| daemon.set_excluded(wparam != 0));
        }
        WM_TRAY => match win::low_word(lparam) {
            NIN_SELECT | NIN_KEYSELECT => {
                open_settings();
            }
            WM_CONTEXTMENU => {
                let (x, y) = win::point_from(wparam);
                show_menu(hwnd, x, y);
            }
            _ => {}
        },
        WM_WTSSESSION_CHANGE => {
            if wparam == WTS_SESSION_UNLOCK as usize {
                with_daemon(|daemon| daemon.send(Request::Reset(ResetCause::Unlock)));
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
                log!("stopping: Windows is signing out, shutting down, or updating Rekey");
                log::flush();
                // A Store update waits for the process to end before it restarts Rekey.
                // SAFETY: destroys rekey's own window; WM_DESTROY then ends the message loop.
                unsafe { DestroyWindow(hwnd) };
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
            open_settings();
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
    let message = saved_catalog().format("error.startFailed", &[("error", error)]);
    win::show_error(&message);
    1
}

/// Takes the daemon's single-instance mutex. `Err` carries the exit code when another daemon
/// already runs or the mutex can't be made.
fn claim(instance: &str, restarted: bool) -> Result<Mutex, i32> {
    let name = win::wide(ipc::daemon_mutex(instance));
    // SAFETY: the name is null-terminated.
    let mutex = Mutex(unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) });
    if mutex.0.is_null() {
        return Err(1);
    }
    if win::last_error() == ERROR_ALREADY_EXISTS {
        if !restarted {
            signal_running_daemon(&ipc::daemon_class(instance));
        }
        return Err(0);
    }
    log::init(ipc::log_file());
    Ok(mutex)
}

fn start_threads(
    config: &Config,
    lang: Toggle,
    hwnd: HWND,
    dry_run: bool,
    trace: bool,
) -> Result<(HookThread, Worker), String> {
    // Only a build for the live check honors the tag, so no setting can make another
    // program's keys count as typed in a release.
    let typed_tag = if cfg!(any(debug_assertions, feature = "e2e")) {
        ipc::typed_tag()
    } else {
        None
    };
    if let Some(tag) = typed_tag {
        log!(
            "keys tagged {tag:#x} count as typed: {}",
            ipc::TYPED_TAG_VAR
        );
    }
    let sources = Sources {
        remap_other_programs: config.input.remap_other_programs,
        typed_tag,
    };
    let hook = HookThread::start(config.groups, sources, lang, trace)?;
    match Worker::start(
        config.exclusions.clone(),
        hook.sender(),
        hwnd,
        dry_run,
        trace,
    ) {
        Ok(worker) => {
            hook.send(Request::Worker(worker.thread_id()));
            Ok((hook, worker))
        }
        Err(error) => {
            hook.stop();
            Err(error)
        }
    }
}

/// The argument a Microsoft Store copy restarts with after an update. A copy started that way
/// while another runs, such as by the startup task, exits without opening settings.
pub const RESTARTED_ARG: &str = "--restarted";

/// Asks Windows to start a Microsoft Store copy again once a Store update has closed it. An
/// installer of Rekey's own starts it again itself. Crashes, hangs, and restarts after a
/// reboot are left out; the startup task covers sign-in.
fn register_restart() {
    if !autostart::package::is_packaged() {
        return;
    }
    let args = win::wide(RESTARTED_ARG);
    // SAFETY: the string is null-terminated, and Windows copies it.
    let result = unsafe {
        RegisterApplicationRestart(
            args.as_ptr(),
            RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_REBOOT,
        )
    };
    if result < 0 {
        log!("error: couldn't ask to restart after Store updates: {result:#010x}");
    }
}

pub fn run(restarted: bool) -> i32 {
    let instance = ipc::instance();
    let mutex = match claim(&instance, restarted) {
        Ok(mutex) => mutex,
        Err(code) => return code,
    };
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

    let hwnd = match create_window(&ipc::daemon_class(&instance)) {
        Ok(hwnd) => hwnd,
        Err(error) => return fail(&error),
    };
    register_restart();
    let welcome = check_first_run(&instance);
    let (config, config_time) = load_config();
    let catalog = Catalog::new(&config.ui.language);
    warn_if_elevated(&catalog);
    diag::set(config.logging.diagnostics);
    let lang = Toggle::read();
    let dry_run = std::env::var(DRY_COMMANDS_VAR).is_ok_and(|value| value == "1");
    if dry_run {
        log!("commands are logged only: {DRY_COMMANDS_VAR}=1");
    }
    let (hook, worker) = match start_threads(&config, lang, hwnd, dry_run, trace) {
        Ok(threads) => threads,
        Err(error) => return fail(&error),
    };
    // SAFETY: GetTickCount64 takes no arguments.
    let now = unsafe { GetTickCount64() };
    let daemon = Daemon {
        hwnd,
        hook: Some(hook),
        worker: Some(worker),
        tray: Tray::new(hwnd, trace, catalog.clone()),
        watchdog: Watchdog::new(now),
        create_failed: false,
        paused: false,
        excluded: false,
        config,
        catalog,
        config_time,
        lang,
        launcher: launcher::Watch::new(launcher::System::new(hwnd)),
        flags: DaemonFlags { tracing: trace },
        settings: None,
        update: update::Watch::start(hwnd),
    };
    daemon.tray.add(daemon.state());
    DAEMON.with(|slot| *slot.borrow_mut() = Some(daemon));
    with_daemon(Daemon::check_launcher);
    if welcome {
        with_daemon(|daemon| daemon.open_settings(true));
    }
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
    fn the_elevated_warning_shows_once_per_data_folder() {
        let dir = std::env::temp_dir().join(format!("rekey-elevated-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(first_warning(&dir));
        assert!(!first_warning(&dir));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_default_instance_welcomes_and_only_once() {
        assert!(first_run("default", false), "no config yet");
        assert!(
            !first_run("default", true),
            "a later start, or a reinstall over a config"
        );
        assert!(!first_run("e2e", false), "a named instance");
    }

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
