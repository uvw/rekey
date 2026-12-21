//! `rekey.exe update check [--auto] | install | restart`: the short-lived helper that talks
//! to GitHub.
//!
//! The daemon and the settings window start it and read what it leaves in `update.json`, so no
//! network code runs in the daemon, where a panic would end the keyboard hook with it.

#![allow(unsafe_code)]

use std::os::windows::io::AsRawHandle as _;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use rekey_core::{Config, Updates, ipc};
use rekey_settings::i18n::Text;
use rekey_update::state::{self, Available, PendingInstall, Settled, State};
use rekey_update::{Client, Error, Install, Manager, Outcome, Release, Source, Version};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE, HANDLE_FLAG_INHERIT, HWND,
    SetHandleInformation,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_SHOWNORMAL, SetTimer};

use crate::log::log;
use crate::unelevate::Apartment;
use crate::{crash, win};

/// `CREATE_NO_WINDOW`, so the MSI's `cmd.exe` waiter flashes no console.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const USAGE: &str = "usage: rekey update check [--auto] | install | restart";
/// The daemon window's timer for the daily check.
pub const TIMER: usize = 3;
/// The first check waits this long after start, so it never slows sign-in.
const FIRST_TICK_MS: u32 = 2 * 60 * 1000;
/// How often the daemon asks whether the daily check is due.
const TICK_MS: u32 = 60 * 60 * 1000;
/// How many of the daemon's 2-second polls after it starts try to empty the download folder.
/// The MSI's waiter and `update restart` hold the installer open until they exit, a few
/// seconds after the MSI started the new daemon.
const CLEANUP_POLLS: u32 = 30;
/// Where both installers record how they installed Rekey: `InstallKind` and `InstallDir`.
#[cfg(not(feature = "install-test"))]
const INSTALL_KEY: &str = r"Software\Rekey";
/// The installer tests' builds install as "Rekey Install Test".
#[cfg(feature = "install-test")]
const INSTALL_KEY: &str = r"Software\Rekey Install Test";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Check {
        auto: bool,
    },
    Install,
    /// Settles the MSI's install and starts Rekey again when it failed. The MSI's waiter
    /// runs it.
    Restart,
}

fn parse(args: &[&str]) -> Option<Action> {
    match args {
        ["check"] => Some(Action::Check { auto: false }),
        ["check", "--auto"] => Some(Action::Check { auto: true }),
        ["install"] => Some(Action::Install),
        ["restart"] => Some(Action::Restart),
        _ => None,
    }
}

pub fn log_file() -> PathBuf {
    ipc::local_dir().join("rekey-update.log")
}

/// Runs the subcommand and returns the exit code.
pub fn run(args: &[&str]) -> i32 {
    let Some(action) = parse(args) else {
        win::console::print(USAGE);
        return 2;
    };
    crate::log::init(log_file());
    crash::install();
    // An elevated helper would download into and run from a folder any program of the user
    // can write, so the updater runs only at normal integrity. With UAC off, every program
    // the user starts is elevated, so the helper gains nothing they don't have.
    if crate::unelevate::elevation() == crate::unelevate::Elevation::Split {
        log!("error: the updater doesn't run as administrator");
        if action != (Action::Check { auto: true }) {
            record_error(&Error::Elevated);
        }
        return 2;
    }
    if action == Action::Restart {
        return restart();
    }
    let Some(_running) = Mutex::acquire(&rekey_update::helper_mutex(&ipc::instance())) else {
        log!("another update check or install is running");
        return rekey_update::EXIT_BUSY;
    };
    let config = load_config();
    let install = detect_install();
    if install == Install::Store {
        log!("the Microsoft Store updates this copy");
        let path = state::path();
        let record = State {
            install: Some(install.name().to_owned()),
            ..State::default()
        };
        if let Err(error) = state::save(&path, &record) {
            crate::log::error("saving update.json", &error);
        }
        return 0;
    }
    if action == Action::Install
        && let Some(error) = refuse_install(install)
    {
        log!("error: {error}");
        record_error(&error);
        return 1;
    }
    match action {
        Action::Check { auto } => check(&config, auto, install),
        Action::Install if install == Install::Portable => open_release_page(),
        Action::Restart => restart(),
        Action::Install => match install_latest(install) {
            Ok(()) => 0,
            Err(error) => {
                log!("error: installing the update: {error}");
                record_error(&error);
                1
            }
        },
    }
}

fn running() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version {
        major: 0,
        minor: 0,
        patch: 0,
    })
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Whether this copy checks on its own: the user's own copy, not a named instance, a copy
/// with its own data folder, or a debug build.
pub fn checks_on_its_own() -> bool {
    let own_data_dir = std::env::var_os(ipc::DATA_DIR_VAR).is_some_and(|dir| !dir.is_empty());
    rekey_update::checks_on_its_own(
        ipc::instance() == "default",
        own_data_dir,
        cfg!(debug_assertions),
    )
}

/// The config, `Ok(None)` when there's no file yet, or `Err` when it doesn't parse.
fn load_config() -> Result<Option<Config>, String> {
    match std::fs::read_to_string(ipc::config_file()) {
        Ok(text) => Config::parse(text.trim_start_matches('\u{feff}'))
            .map(Some)
            .map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Whether the daily check may run. A config that doesn't parse skips it, so a typo can't
/// turn checks back on after the user switched them off.
fn auto_check_allowed(config: &Result<Option<Config>, String>) -> bool {
    match config {
        Ok(config) => config.clone().unwrap_or_default().updates.enabled,
        Err(_) => false,
    }
}

fn check(config: &Result<Option<Config>, String>, auto: bool, install: Install) -> i32 {
    if auto && !checks_on_its_own() {
        return 0;
    }
    if auto && !auto_check_allowed(config) {
        if let Err(error) = config {
            log!("skipping the daily update check: the config has an error: {error}");
        }
        return 0;
    }
    let path = state::path();
    let mut record = state::load(&path);
    let now = now();
    if settle(&mut record, now, false) != Settled::Nothing {
        let _ = state::save(&path, &record);
    }
    let pending = record
        .pending_install
        .as_ref()
        .map(|pending| pending.version.as_str());
    rekey_update::clean_downloads(&download_dir(), pending);
    if auto && !state::check_due(record.last_check, now) {
        return 0;
    }
    record.install = Some(install.name().to_owned());
    let client = Client::new(env!("CARGO_PKG_VERSION"));
    match rekey_update::check(&client, &Source::release(), running()) {
        Ok(outcome) => {
            record.last_check = Some(now);
            record.error = None;
            record.error_kind = None;
            match outcome {
                Outcome::Available(release) => {
                    record.available = offer(&client, install, &release);
                }
                Outcome::UpToDate => {
                    log!("rekey is up to date");
                    record.available = None;
                }
            }
        }
        Err(Error::NoRelease) => {
            log!("no release is published yet");
            record.last_check = Some(now);
            record.available = None;
            record.error = Some(Error::NoRelease.to_string());
            record.error_kind = Some(Error::NoRelease.kind().to_owned());
        }
        Err(error) => {
            log!("error: checking for updates: {error}");
            record.error = Some(error.to_string());
            record.error_kind = Some(error.kind().to_owned());
        }
    }
    if let Err(error) = state::save(&path, &record) {
        crate::log::error("saving update.json", &error);
    }
    i32::from(record.error.is_some())
}

/// What to offer for `release`. A managed copy offers only a version its package manager
/// has, and only it ever asks one.
fn offer(client: &Client, install: Install, release: &Release) -> Option<Available> {
    let offered = rekey_update::offered_version(install, release.version, running(), |manager| {
        rekey_update::packaged_version(client, manager, manager.feed_url())
    });
    let version = match offered {
        Ok(Some(version)) => version,
        Ok(None) => {
            log!(
                "rekey {} is out, but {} doesn't offer a newer version yet",
                release.version,
                install.name()
            );
            return None;
        }
        Err(error) => {
            log!(
                "rekey {} is out, but asking {} for it failed: {error}",
                release.version,
                install.name()
            );
            return None;
        }
    };
    log!("rekey {version} is available");
    let page = if version == release.version {
        release.page.clone()
    } else {
        format!("{}tag/v{version}", Source::release().page_prefix)
    };
    Some(Available {
        version: version.to_string(),
        page,
    })
}

/// Why `install` may not download and run an installer, when a package manager updates it.
fn refuse_install(install: Install) -> Option<Error> {
    match install {
        Install::Managed(manager) => Some(Error::Managed(manager)),
        Install::Setup | Install::Msi | Install::Portable | Install::Store => None,
    }
}

/// A portable copy can't install, so "install" opens the page of the release on offer.
fn open_release_page() -> i32 {
    let record = state::load(&state::path());
    let page = record
        .available
        .map(|available| available.page)
        .filter(|page| rekey_update::is_release_page(page, &Source::release()))
        .unwrap_or_else(|| format!("{}latest", Source::release().page_prefix));
    match launch(Path::new(&page), "") {
        Ok(()) => 0,
        Err(error) => {
            log!("error: opening the release page: {error}");
            1
        }
    }
}

/// The version an install updates from, and where it gets its release, keys, and files. A
/// test sets its own version and points it at a local server and a scratch folder.
struct Origin<'a> {
    running: Version,
    client: Client,
    source: Source,
    keys: &'a [&'a str],
    /// `update.json`.
    state: PathBuf,
    downloads: PathBuf,
}

impl Origin<'static> {
    fn release() -> Self {
        Self {
            running: running(),
            client: Client::new(env!("CARGO_PKG_VERSION")),
            source: Source::release(),
            keys: rekey_update::RELEASE_KEYS,
            state: state::path(),
            downloads: download_dir(),
        }
    }
}

/// Starts a verified installer: the program and arguments from
/// [`rekey_update::installer_command`], and the locked download.
type Start<'a> =
    &'a dyn Fn(Install, &Path, &[String], &rekey_update::Download) -> Result<(), String>;

/// Checks again, so the download comes from the release GitHub calls latest now, then
/// downloads, verifies, and starts its installer.
fn install_latest(install: Install) -> Result<(), Error> {
    install_from(&Origin::release(), install, &start_installer)
}

fn install_from(origin: &Origin, install: Install, start: Start) -> Result<(), Error> {
    // Up to date or no release at all means the release on offer was pulled, or this copy
    // got there another way, so it's offered no longer.
    match rekey_update::check(&origin.client, &origin.source, origin.running) {
        Ok(Outcome::Available(release)) => download_and_run(origin, &release, install, start),
        Ok(Outcome::UpToDate) => {
            log!("rekey is up to date; nothing to install");
            withdraw_offer(&origin.state);
            Ok(())
        }
        Err(Error::NoRelease) => {
            withdraw_offer(&origin.state);
            Err(Error::NoRelease)
        }
        Err(error) => Err(error),
    }
}

fn withdraw_offer(path: &Path) {
    let mut record = state::load(path);
    record.available = None;
    if let Err(error) = state::save(path, &record) {
        crate::log::error("saving update.json", &error);
    }
}

/// Where verified installers wait for their install, in the user's temp folder.
#[cfg(not(feature = "install-test"))]
fn download_dir() -> PathBuf {
    std::env::temp_dir().join("rekey-update")
}

/// The installer tests' builds keep their downloads in their data folder, clear of the user's
/// own Rekey, which empties `%TEMP%\rekey-update` after an update.
#[cfg(feature = "install-test")]
fn download_dir() -> PathBuf {
    ipc::local_dir().join("rekey-update")
}

fn download_and_run(
    origin: &Origin,
    release: &Release,
    install: Install,
    start: Start,
) -> Result<(), Error> {
    log!("downloading rekey {}", release.version);
    let installer = rekey_update::download(
        &origin.client,
        release,
        install,
        &origin.downloads,
        origin.keys,
    )?;
    let (program, args) = rekey_update::installer_command(install, &installer.path, &system_dir())
        .ok_or(Error::Portable)?;
    log!("verified {}; starting it", installer.path.display());
    let path = &origin.state;
    let mut record = state::load(path);
    record.error = None;
    record.error_kind = None;
    record.pending_install = Some(PendingInstall {
        version: release.version.to_string(),
        started: now(),
    });
    let _ = state::save(path, &record);
    if let Err(error) = start(install, &program, &args, &installer) {
        record.pending_install = None;
        let _ = state::save(path, &record);
        return Err(Error::Io(error));
    }
    Ok(())
}

fn start_installer(
    install: Install,
    program: &Path,
    args: &[String],
    installer: &rekey_update::Download,
) -> Result<(), String> {
    if install == Install::Msi {
        start_msi(&system_dir(), program, args, installer)
    } else {
        // The running setup program's image can't be changed or deleted, so the lock can go.
        launch(program, &command_line(args))
    }
}

/// Starts `msiexec` through a `cmd.exe` that waits for it, then runs
/// `rekey.exe update restart`. A failed MSI rolls back and leaves Rekey closed, and the
/// helper can't wait itself: its own `rekey.exe` can't be replaced while it runs. The waiter
/// inherits the installer's lock and holds it through the install, and `update restart`
/// inherits it too, so the daemon empties the download folder once both exit.
fn start_msi(
    system: &Path,
    msiexec: &Path,
    args: &[String],
    installer: &rekey_update::Download,
) -> Result<(), String> {
    let rekey = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut waiter = waiter(system, msiexec, args, &rekey, &["update", "restart"])?;
    let lock = installer.lock().as_raw_handle();
    // SAFETY: the handle is open for this call.
    if unsafe { SetHandleInformation(lock, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
        return Err(format!(
            "couldn't share the installer's lock: {}",
            std::io::Error::last_os_error()
        ));
    }
    waiter
        .spawn()
        .map(drop)
        .map_err(|error| format!("couldn't start {}: {error}", msiexec.display()))
}

/// A hidden `cmd.exe` that runs `program` with `args`, waits for it whatever its exit code,
/// then starts `then` with `then_args`. `start /b` keeps a console program in the hidden
/// console instead of opening a window. A windowed one such as `msiexec` shows as usual.
///
/// A word with anything but letters, digits, and `/=_.:\-` reaches `cmd` through an
/// environment variable, which `cmd` expands once, so a path with `%`, `&`, or `!` stays as
/// it is.
///
/// # Errors
/// When a word holds `"`, which no Windows path does.
fn waiter(
    system: &Path,
    program: &Path,
    args: &[String],
    then: &Path,
    then_args: &[&str],
) -> Result<Command, String> {
    let mut env = Vec::new();
    let mut word = |word: &str| -> Result<String, String> {
        if word.contains('"') {
            return Err(format!("{word} holds a quote"));
        }
        if word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/=_.:\\-".contains(c))
        {
            return Ok(word.to_owned());
        }
        let name = format!("REKEY_WAITER_{}", env.len());
        let quoted = format!("\"%{name}%\"");
        env.push((name, word.to_owned()));
        Ok(quoted)
    };
    let mut first = vec![word(&program.display().to_string())?];
    for arg in args {
        first.push(word(arg)?);
    }
    let mut second = vec![word(&then.display().to_string())?];
    for arg in then_args {
        second.push(word(arg)?);
    }
    let mut command = Command::new(system.join("cmd.exe"));
    command
        .raw_arg(format!(
            "/d /v:off /s /c \"start \"\" /b /wait {} & {}\"",
            first.join(" "),
            second.join(" ")
        ))
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    Ok(command)
}

/// `update restart`, which the MSI's waiter runs once `msiexec` exits. The version now
/// installed says whether the MSI worked, whatever its exit code. After a failure the old
/// copy is back: it records the failure and starts again, unless it never quit. It starts
/// the daemon through the shell, so the daemon doesn't inherit the installer's lock.
fn restart() -> i32 {
    match settle_on_disk(true) {
        Settled::Failed if !daemon_running() => i32::from(!start_daemon()),
        _ => 0,
    }
}

fn daemon_running() -> bool {
    let class = win::wide(ipc::daemon_class(&ipc::instance()));
    // SAFETY: the class name is null-terminated.
    !unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) }.is_null()
}

/// Starts this copy's daemon, at the helper's normal integrity. Returns whether it started.
fn start_daemon() -> bool {
    let started = std::env::current_exe()
        .map_err(|error| error.to_string())
        .and_then(|exe| launch(&exe, ""));
    match started {
        Ok(()) => {
            log!("started rekey again");
            true
        }
        Err(error) => {
            log!("error: starting rekey again: {error}");
            false
        }
    }
}

/// Empties the download folder when no helper runs and no install is pending. Returns
/// whether the folder is gone.
fn clean_idle_downloads() -> bool {
    let dir = download_dir();
    if !dir.exists() {
        return true;
    }
    let Some(_idle) = Mutex::acquire(&rekey_update::helper_mutex(&ipc::instance())) else {
        return false;
    };
    if state::load(&state::path()).pending_install.is_some() {
        return false;
    }
    rekey_update::clean_downloads(&dir, None);
    !dir.exists()
}

/// Settles a pending install against the running version, logging the outcome.
fn settle(record: &mut State, now: u64, fresh_start: bool) -> Settled {
    let settled = record.settle_install(running(), now, fresh_start);
    match settled {
        Settled::Nothing => {}
        Settled::Installed => {
            log!("updated to rekey {}", running());
            rekey_update::clean_downloads(&download_dir(), None);
        }
        Settled::Failed => log!("error: {}", record.error.as_deref().unwrap_or_default()),
    }
    settled
}

/// Reports a pending install that never finished, so the failure shows in settings.
fn settle_on_disk(fresh_start: bool) -> Settled {
    let path = state::path();
    let mut record = state::load(&path);
    let settled = settle(&mut record, now(), fresh_start);
    if settled != Settled::Nothing
        && let Err(error) = state::save(&path, &record)
    {
        crate::log::error("saving update.json", &error);
    }
    settled
}

fn record_error(error: &Error) {
    let path = state::path();
    let mut record: State = state::load(&path);
    record.error = Some(error.to_string());
    record.error_kind = Some(error.kind().to_owned());
    if let Err(error) = state::save(&path, &record) {
        crate::log::error("saving update.json", &error);
    }
}

/// Joins arguments the way `CommandLineToArgvW` splits them. Release paths never hold
/// quotes, so quoting a space-holding argument is enough.
fn command_line(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.contains([' ', '\t']) {
                format!("\"{arg}\"")
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `System32`, from Windows rather than `%SystemRoot%`, which the environment could point
/// elsewhere.
pub(crate) fn system_dir() -> PathBuf {
    let mut buffer = [0u16; 260];
    // SAFETY: the length passed matches the buffer.
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), 260) };
    match usize::try_from(len) {
        Ok(len) if len > 0 && len < buffer.len() => {
            PathBuf::from(String::from_utf16_lossy(&buffer[..len]))
        }
        _ => PathBuf::from(r"C:\Windows\System32"),
    }
}

/// Starts a program or opens a page through the shell. The helper exits right after, so an
/// installer can replace `rekey.exe`.
///
/// `ShellExecuteW` may hand the work to shell extensions that need a single-threaded COM
/// apartment, so the thread enters one first. A thread already in a multithreaded
/// apartment stays in it.
fn launch(program: &Path, parameters: &str) -> Result<(), String> {
    let _apartment = Apartment::enter().ok();
    let open = win::wide("open");
    let file = win::wide(program);
    let parameters = win::wide(parameters);
    // SAFETY: every string is null-terminated and outlives the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            open.as_ptr(),
            file.as_ptr(),
            parameters.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err(format!(
            "couldn't start {}: code {}",
            program.display(),
            result as isize
        ))
    }
}

/// How this copy was installed. A copy with package identity is the Store's to update, even
/// started by path from `WindowsApps`. Both installers are per-user and write `InstallKind`
/// (`setup` or `msi`) and `InstallDir` under `HKCU\Software\Rekey`. A package manager leaves
/// `rekey.managed` beside `rekey.exe`. A copy anywhere else, such as the ZIP or a build, is
/// portable, whatever its folder is called.
pub fn detect_install() -> Install {
    if rekey_settings::autostart::package::is_packaged() {
        return Install::Store;
    }
    let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    else {
        return Install::Portable;
    };
    let managed = Manager::detect(&exe_dir);
    let kind = registry_string(INSTALL_KEY, "InstallKind");
    let dir = registry_string(INSTALL_KEY, "InstallDir");
    install_kind(&exe_dir, managed, kind.as_deref(), dir.as_deref())
}

fn install_kind(
    exe_dir: &Path,
    managed: Option<Manager>,
    kind: Option<&str>,
    dir: Option<&str>,
) -> Install {
    let normalize = |path: &str| path.trim_end_matches('\\').to_lowercase();
    let here = normalize(&exe_dir.display().to_string());
    if let Some(manager) = managed {
        return Install::Managed(manager);
    }
    if dir.is_none_or(|dir| normalize(dir) != here) {
        return Install::Portable;
    }
    match kind {
        Some("setup") => Install::Setup,
        Some("msi") => Install::Msi,
        _ => Install::Portable,
    }
}

/// A string value under `HKEY_CURRENT_USER`.
fn registry_string(key: &str, name: &str) -> Option<String> {
    let key = win::wide(key);
    let name = win::wide(name);
    let mut buffer = [0u16; 1024];
    let mut size = u32::try_from(size_of_val(&buffer)).unwrap_or(0);
    // SAFETY: the strings are null-terminated, and `size` holds the buffer's size in bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = usize::try_from(size).unwrap_or(0) / 2;
    let text = &buffer[..len.min(buffer.len())];
    let text = text.split(|unit| *unit == 0).next().unwrap_or_default();
    Some(String::from_utf16_lossy(text))
}

/// The daemon's view of updates: the release `update.json` offers, and the helper it started.
#[derive(Debug)]
pub struct Watch {
    hwnd: HWND,
    install: Install,
    modified: Option<SystemTime>,
    available: Option<Version>,
    /// The `rekey.exe update` the daemon started, while it may still run.
    helper: Option<Child>,
    /// Polls left to empty the download folder.
    cleanup_polls: u32,
}

impl Watch {
    /// Starts the daemon window's timer for the daily check.
    pub fn start(hwnd: HWND) -> Self {
        // SAFETY: a timer on Rekey's own window.
        unsafe { SetTimer(hwnd, TIMER, FIRST_TICK_MS, None) };
        let watch = Self {
            hwnd,
            install: detect_install(),
            modified: None,
            available: None,
            helper: None,
            // Every instance shares %TEMP%\rekey-update, so only the user's own copy empties it.
            cleanup_polls: if cfg!(feature = "install-test") || ipc::instance() == "default" {
                CLEANUP_POLLS
            } else {
                0
            },
        };
        settle_on_disk(true);
        watch
    }

    /// Rereads `update.json` when it changed. Returns whether the release on offer changed.
    /// Soon after the daemon starts, it also empties the download folder an update left.
    pub fn poll(&mut self) -> bool {
        if self.cleanup_polls > 0 {
            self.cleanup_polls = if clean_idle_downloads() {
                0
            } else {
                self.cleanup_polls - 1
            };
        }
        let path = state::path();
        let modified = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .ok();
        if modified == self.modified {
            return false;
        }
        self.modified = modified;
        let record = state::load(&path);
        let available = record.newer_than(running()).map(|(version, _)| version);
        let changed = available != self.available;
        self.available = available;
        changed
    }

    /// The release to offer. A Store copy offers none, even when another copy's check left
    /// one in `update.json`.
    pub fn available(&self) -> Option<Version> {
        self.available.filter(|_| self.install != Install::Store)
    }

    /// The tray menu item for the release on offer.
    pub fn menu_label(&self) -> Option<Text> {
        let version = self.available()?;
        let key = match self.install {
            Install::Setup | Install::Msi => "tray.install",
            Install::Portable => "tray.download",
            Install::Managed(manager) => {
                return Some(
                    Text::new("tray.managed")
                        .with("version", version)
                        .with("command", manager.update_command()),
                );
            }
            Install::Store => return None,
        };
        Some(Text::new(key).with("version", version))
    }

    /// The package manager that updates this copy, whose tray item opens settings instead of
    /// installing.
    pub fn manager(&self) -> Option<Manager> {
        match self.install {
            Install::Managed(manager) => Some(manager),
            _ => None,
        }
    }

    /// Installs the release on offer, or opens its page for a portable copy.
    pub fn act(&mut self) {
        if let Some(version) = self.available() {
            log!("installing rekey {version}");
            self.spawn(&["update", "install"]);
        }
    }

    /// Starts the daily check when it's due, on the user's own copy with updates on.
    pub fn tick(&mut self, updates: Updates) {
        // SAFETY: replaces the first, longer delay with the hourly one.
        unsafe { SetTimer(self.hwnd, TIMER, TICK_MS, None) };
        settle_on_disk(false);
        let store = self.install == Install::Store;
        if store || !updates.enabled || !checks_on_its_own() || self.helper_running() {
            return;
        }
        if state::check_due(state::load(&state::path()).last_check, now()) {
            self.spawn(&["update", "check", "--auto"]);
        }
    }

    fn helper_running(&mut self) -> bool {
        self.helper
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    }

    fn spawn(&mut self, args: &[&str]) {
        if self.helper_running() {
            log!("the updater is already running");
            return;
        }
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(error) => return crate::log::error("finding rekey.exe", &error),
        };
        match std::process::Command::new(&exe).args(args).spawn() {
            Ok(helper) => self.helper = Some(helper),
            Err(error) => crate::log::error("starting the updater", &error),
        }
    }
}

/// A named mutex held while one helper runs, so the daemon's daily check and a click in
/// settings never download at once.
struct Mutex(HANDLE);

impl Mutex {
    fn acquire(name: &str) -> Option<Self> {
        let name = win::wide(name);
        // SAFETY: the name is null-terminated.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        let mutex = Self(handle);
        (win::last_error() != ERROR_ALREADY_EXISTS).then_some(mutex)
    }
}

impl Drop for Mutex {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW.
        unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system32_comes_from_windows() {
        let dir = system_dir();
        assert!(dir.join("msiexec.exe").is_file(), "{}", dir.display());
        assert!(dir.join("cmd.exe").is_file());
    }

    #[test]
    fn a_broken_config_skips_the_daily_check() {
        assert!(
            auto_check_allowed(&Ok(None)),
            "no file yet: the default is on"
        );
        let off = Config::parse("[updates]\nenabled = false\n").unwrap();
        assert!(!auto_check_allowed(&Ok(Some(off))));
        assert!(auto_check_allowed(&Ok(Some(Config::default()))));
        assert!(!auto_check_allowed(&Err("line 1: expected".to_owned())));
    }

    #[test]
    fn parses_the_subcommand() {
        assert_eq!(parse(&["check"]), Some(Action::Check { auto: false }));
        assert_eq!(
            parse(&["check", "--auto"]),
            Some(Action::Check { auto: true })
        );
        assert_eq!(parse(&["install"]), Some(Action::Install));
        assert_eq!(parse(&["restart"]), Some(Action::Restart));
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&["install", "--auto"]), None);
    }

    #[test]
    fn the_waiter_passes_odd_paths_through_the_environment() {
        let system = Path::new(r"C:\Windows\System32");
        let args = [
            "/i",
            r"C:\Users\100%\A&B\Rekey_0.2.0_x64.msi",
            "REKEY_RELAUNCH=1",
        ]
        .map(String::from);
        let rekey = Path::new(r"C:\Users\A B\rekey.exe");
        let command = waiter(
            system,
            &system.join("msiexec.exe"),
            &args,
            rekey,
            &["update", "restart"],
        )
        .unwrap();
        let line: Vec<_> = command.get_args().collect();
        assert_eq!(
            line,
            [
                r#"/d /v:off /s /c "start "" /b /wait C:\Windows\System32\msiexec.exe /i "%REKEY_WAITER_0%" REKEY_RELAUNCH=1 & "%REKEY_WAITER_1%" update restart""#
            ]
        );
        let env: Vec<_> = command.get_envs().collect();
        assert!(env.contains(&(
            std::ffi::OsStr::new("REKEY_WAITER_0"),
            Some(std::ffi::OsStr::new(args[1].as_str()))
        )));
        assert!(env.contains(&(
            std::ffi::OsStr::new("REKEY_WAITER_1"),
            Some(rekey.as_os_str())
        )));
        let quoted = ["/i", r#"C:\a"b.msi"#].map(String::from);
        assert!(waiter(system, Path::new("msiexec.exe"), &quoted, rekey, &[]).is_err());
    }

    /// Runs the real `cmd.exe`: a program that fails with a negative exit code, then `tar.exe`
    /// writing into a folder whose name `cmd` would otherwise expand or split.
    #[test]
    fn the_waiter_runs_the_second_program_whatever_the_first_returns() {
        let system = system_dir();
        let dir = std::env::temp_dir().join(format!(
            "rekey waiter {} %PATH% & !OS! ^x",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("seed.txt"), b"x").unwrap();
        for code in ["-1", "0"] {
            let out = dir.join(format!("ran{code}.tar"));
            let first = ["/d", "/c", "exit", code].map(String::from);
            let out_arg = out.display().to_string();
            let dir_arg = dir.display().to_string();
            let status = waiter(
                &system,
                &system.join("cmd.exe"),
                &first,
                &system.join("tar.exe"),
                &["-cf", &out_arg, "-C", &dir_arg, "seed.txt"],
            )
            .unwrap()
            .status()
            .unwrap();
            assert!(status.success(), "{status}");
            assert!(
                out.is_file(),
                "exit {code}: {} wasn't written",
                out.display()
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn quotes_arguments_with_spaces() {
        let args = ["/i", r"C:\Users\A B\Temp\rekey.msi", "/passive"].map(String::from);
        assert_eq!(
            command_line(&args),
            r#"/i "C:\Users\A B\Temp\rekey.msi" /passive"#
        );
    }

    #[test]
    fn the_install_must_be_this_copy() {
        let dir = r"C:\Users\a\AppData\Local\Programs\Rekey";
        let exe_dir = Path::new(dir);
        assert_eq!(
            install_kind(exe_dir, None, Some("setup"), Some(dir)),
            Install::Setup
        );
        assert_eq!(
            install_kind(
                exe_dir,
                None,
                Some("msi"),
                Some(&format!("{}\\", dir.to_lowercase()))
            ),
            Install::Msi,
            "the MSI writes a trailing backslash"
        );
        assert_eq!(
            install_kind(Path::new(r"D:\tools\rekey"), None, Some("setup"), Some(dir)),
            Install::Portable,
            "a portable copy beside an installed one"
        );
        assert_eq!(install_kind(exe_dir, None, None, None), Install::Portable);
        assert_eq!(
            install_kind(exe_dir, None, Some("zip"), Some(dir)),
            Install::Portable
        );
        assert_eq!(
            install_kind(Path::new(r"D:\Tools\WindowsApps\Rekey"), None, None, None),
            Install::Portable,
            "only package identity makes a Store copy, not the folder's name"
        );
    }

    #[test]
    fn a_marker_makes_the_copy_managed() {
        let choco = Path::new(r"C:\ProgramData\chocolatey\lib\rekey\tools\rekey");
        let chocolatey = Some(Manager::Chocolatey);
        assert_eq!(
            install_kind(choco, chocolatey, None, None),
            Install::Managed(Manager::Chocolatey)
        );
        let dir = r"C:\Users\a\AppData\Local\Programs\Rekey";
        assert_eq!(
            install_kind(
                Path::new(dir),
                Some(Manager::Scoop),
                Some("setup"),
                Some(dir)
            ),
            Install::Managed(Manager::Scoop),
            "the marker wins over the installers' record"
        );
    }

    #[test]
    fn a_managed_copy_refuses_to_install() {
        for manager in [Manager::Chocolatey, Manager::Scoop] {
            assert!(matches!(
                refuse_install(Install::Managed(manager)),
                Some(Error::Managed(m)) if m == manager
            ));
        }
        for install in [Install::Setup, Install::Msi, Install::Portable] {
            assert!(refuse_install(install).is_none(), "{install:?}");
        }
    }

    type Routes = std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>>;

    /// A fake GitHub on 127.0.0.1 that answers each path from `routes`, and 404 otherwise.
    /// Returns its base URL.
    fn serve(routes: Routes) -> String {
        use std::io::{BufRead as _, BufReader, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
                let mut header = String::new();
                while reader.read_line(&mut header).is_ok_and(|n| n > 0) && header != "\r\n" {
                    header.clear();
                }
                let found = routes.lock().unwrap().get(&path).cloned();
                let (status, body) = found.map_or((404, b"{}".to_vec()), |body| (200, body));
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            }
        });
        base
    }

    const INSTALLER: &[u8] = b"rekey test installer\n";
    const TEST_KEY: &str = include_str!("../../rekey-update/tests/fixtures/test.pub");
    /// The version the tests update from, older than the 0.2.0 the signatures name whatever
    /// this build's own version is.
    const RUNNING: &str = "0.1.0";

    /// Publishes `latest` with the setup program, the MSI, and `checksums.txt`, plus the
    /// installers' signatures by the test key, which name 0.2.0's files. Returns an origin
    /// that updates `RUNNING` from it into `dir`.
    fn origin(latest: &str, dir: &Path) -> Origin<'static> {
        let routes = Routes::default();
        let base = serve(std::sync::Arc::clone(&routes));
        let download = format!("/uvw/rekey/releases/download/v{latest}");
        let setup = format!("Rekey_{latest}_x64-setup.exe");
        let msi = format!("Rekey_{latest}_x64.msi");
        let hash = rekey_update::sha256_hex(INSTALLER);
        let files = [
            (setup.clone(), INSTALLER.to_vec()),
            (msi.clone(), INSTALLER.to_vec()),
            (
                format!("{setup}.minisig"),
                include_bytes!("../../rekey-update/tests/fixtures/setup.minisig").to_vec(),
            ),
            (
                format!("{msi}.minisig"),
                include_bytes!("../../rekey-update/tests/fixtures/msi.minisig").to_vec(),
            ),
            (
                "checksums.txt".to_owned(),
                format!("{hash}  {setup}\n{hash}  {msi}\n").into_bytes(),
            ),
        ];
        let assets: Vec<String> = files
            .iter()
            .map(|(name, _)| {
                format!(
                    r#"{{"name":"{name}","size":21,"browser_download_url":"{base}{download}/{name}"}}"#
                )
            })
            .collect();
        let json = format!(
            r#"{{"tag_name":"v{latest}","html_url":"{base}/uvw/rekey/releases/tag/v{latest}","draft":false,"prerelease":false,"assets":[{}]}}"#,
            assets.join(",")
        );
        let mut table = routes.lock().unwrap();
        for (name, body) in files {
            table.insert(format!("{download}/{name}"), body);
        }
        table.insert("/latest".to_owned(), json.into_bytes());
        drop(table);
        Origin {
            running: Version::parse(RUNNING).unwrap(),
            client: Client::insecure_for_tests("0.0.0"),
            source: Source {
                latest_url: format!("{base}/latest"),
                download_prefix: format!("{base}/uvw/rekey/releases/download/"),
                page_prefix: format!("{base}/uvw/rekey/releases/"),
            },
            keys: &[TEST_KEY],
            state: dir.join("update.json"),
            downloads: dir.join("downloads"),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join("rekey-update-install-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The install path the tray and settings start, from the check to the installer's
    /// command, against a local release signed by the test key. Only the start is a
    /// stand-in, so no installer runs.
    #[test]
    fn installs_the_latest_release_with_each_installers_quiet_command() {
        let system = system_dir();
        let cases = [
            (
                Install::Setup,
                "Rekey_0.2.0_x64-setup.exe",
                vec!["/S", "/RELAUNCH"],
            ),
            (
                Install::Msi,
                "msiexec.exe",
                vec!["/i", "MSI", "/passive", "/norestart", "REKEY_RELAUNCH=1"],
            ),
        ];
        for (install, program_name, want_args) in cases {
            let dir = scratch(install.name());
            let origin = origin("0.2.0", &dir);
            let started = std::cell::RefCell::new(None);
            let start = |kind: Install,
                         program: &Path,
                         args: &[String],
                         download: &rekey_update::Download| {
                let pending = state::load(&origin.state).pending_install;
                assert_eq!(
                    pending.map(|p| p.version).as_deref(),
                    Some("0.2.0"),
                    "recorded first"
                );
                assert_eq!(std::fs::read(&download.path).unwrap(), INSTALLER);
                assert!(
                    std::fs::remove_file(&download.path).is_err(),
                    "still locked"
                );
                *started.borrow_mut() = Some((
                    kind,
                    program.to_owned(),
                    args.to_vec(),
                    download.path.clone(),
                ));
                Ok(())
            };
            install_from(&origin, install, &start).unwrap();
            let (kind, program, args, path) = started.into_inner().expect("an installer started");
            assert_eq!(kind, install);
            assert_eq!(path.parent(), Some(origin.downloads.as_path()));
            assert_eq!(program.file_name().unwrap(), program_name);
            if install == Install::Msi {
                assert_eq!(program, system.join("msiexec.exe"));
            }
            let msi = path.display().to_string();
            let want: Vec<String> = want_args
                .iter()
                .map(|arg| {
                    if *arg == "MSI" {
                        msi.clone()
                    } else {
                        (*arg).to_owned()
                    }
                })
                .collect();
            assert_eq!(args, want);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn an_installer_that_wont_start_leaves_no_pending_install() {
        let dir = scratch("no-start");
        let origin = origin("0.2.0", &dir);
        let result = install_from(&origin, Install::Setup, &|_, _, _, _| {
            Err("blocked".to_owned())
        });
        assert!(
            matches!(result, Err(Error::Io(ref e)) if e == "blocked"),
            "{result:?}"
        );
        let record = state::load(&origin.state);
        assert!(record.pending_install.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_newer_withdraws_the_offer_and_starts_nothing() {
        let dir = scratch("up-to-date");
        let origin = origin(RUNNING, &dir);
        let record = State {
            available: Some(Available {
                version: "0.2.0".to_owned(),
                page: "https://github.com/uvw/rekey/releases/tag/v0.2.0".to_owned(),
            }),
            ..State::default()
        };
        state::save(&origin.state, &record).unwrap();
        install_from(&origin, Install::Setup, &|_, _, _, _| {
            panic!("nothing to install")
        })
        .unwrap();
        assert!(state::load(&origin.state).available.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_portable_copy_downloads_nothing() {
        let dir = scratch("portable");
        let origin = origin("0.2.0", &dir);
        let result = install_from(&origin, Install::Portable, &|_, _, _, _| {
            panic!("no installer")
        });
        assert!(matches!(result, Err(Error::Portable)), "{result:?}");
        assert!(!origin.downloads.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
