//! The API's view of Windows: the daemon's window, the shell, and the user's theme.

#![allow(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, PoisonError};

use rekey_core::ipc::{self, DaemonFlags, DaemonState};
use rekey_core::launcher::{PowerToys, Running};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_DONTADDTORECENT, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OPENFILENAMEW,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowThreadProcessId, HWND_MESSAGE, RegisterWindowMessageW,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SW_SHOWNORMAL, SendMessageTimeoutW,
};

use crate::api::{Accent, Conflict, Daemon, System, Update};
use crate::i18n::Text;
use crate::{autostart, registry, wide};

const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const ACCENT_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";
/// The page asks for the daemon's state every 2 seconds on the UI thread, so a hung daemon
/// may stall the window only this long.
const REPLY_TIMEOUT_MS: u32 = 100;

/// Whether apps use the dark theme.
pub fn dark_mode() -> bool {
    registry::read_dword(PERSONALIZE_KEY, "AppsUseLightTheme") == Some(0)
}

/// Windows' accent palette holds eight RGBA shades from lightest to darkest. Windows 11
/// fills controls with the first darker shade in light mode and the second lighter shade in
/// dark mode.
fn accent() -> Option<Accent> {
    let palette = registry::read_binary(ACCENT_KEY, "AccentPalette")?;
    let shade = |index: usize| {
        let rgb = palette.get(index * 4..index * 4 + 3)?;
        Some(u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]))
    };
    Some(Accent {
        light: shade(4)?,
        dark: shade(1)?,
    })
}

/// The ID and file name of each running process.
fn processes() -> Vec<(u32, String)> {
    let mut names = Vec::new();
    // SAFETY: the snapshot handle is closed below, and `entry` carries its size as the
    // functions require.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return names;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or(0),
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &raw mut entry) != 0;
        while more {
            let length = entry
                .szExeFile
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(0);
            let name = String::from_utf16_lossy(&entry.szExeFile[..length]);
            names.push((entry.th32ProcessID, name));
            more = Process32NextW(snapshot, &raw mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    names
}

/// `PowerToys`' launcher settings, and which launchers run. Takes a process snapshot, so
/// it belongs on a thread that may take a few milliseconds.
fn powertoys() -> PowerToys {
    let mut powertoys = std::env::var_os("LOCALAPPDATA").map_or_else(PowerToys::default, |local| {
        PowerToys::read(&PathBuf::from(local))
    });
    powertoys.running = running_launchers();
    powertoys
}

/// Which launchers run. Takes a process snapshot, a few milliseconds of work.
fn running_launchers() -> Running {
    let processes = processes();
    Running::from_processes(processes.iter().map(|(_, name)| name.as_str()))
}

/// The ID and file name of each launcher process. Takes a process snapshot, a few
/// milliseconds of work.
pub fn launcher_processes() -> Vec<(u32, String)> {
    let mut processes = processes();
    processes.retain(|(_, name)| Running::from_processes([name.as_str()]) != Running::default());
    processes
}

/// The process that runs an `AutoHotkey` script. Every script, compiled or not, has a
/// hidden window of this class.
fn autohotkey_process() -> Option<u32> {
    let class = wide("AutoHotkey");
    // SAFETY: `class` is NUL-terminated, and `id` outlives the call.
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), null());
        if hwnd.is_null() {
            return None;
        }
        let mut id = 0;
        GetWindowThreadProcessId(hwnd, &raw mut id);
        Some(id)
    }
}

/// Shows the system's Open dialog for a program and returns the chosen path.
fn pick_program(owner: HWND, labels: &[String; 3]) -> Option<String> {
    let [title, programs, all] = labels;
    let filter: Vec<u16> = format!("{programs} (*.exe)\0*.exe\0{all}\0*.*\0\0")
        .encode_utf16()
        .collect();
    let title = wide(title);
    let mut file = vec![0u16; 32_768];
    // SAFETY: the buffers outlive the call, `nMaxFile` is the file buffer's length, and the
    // filter ends with two NULs as the dialog requires.
    unsafe {
        CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let mut dialog = OPENFILENAMEW {
            lStructSize: u32::try_from(size_of::<OPENFILENAMEW>()).unwrap_or(0),
            hwndOwner: owner,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: file.as_mut_ptr(),
            nMaxFile: u32::try_from(file.len()).unwrap_or(0),
            lpstrTitle: title.as_ptr(),
            Flags: OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT,
            ..Default::default()
        };
        if GetOpenFileNameW(&raw mut dialog) == 0 {
            return None;
        }
    }
    let length = file.iter().position(|&unit| unit == 0).unwrap_or(0);
    Some(String::from_utf16_lossy(&file[..length]))
}

/// The Browse button's dialog. It runs on its own thread, because a modal dialog inside a
/// `WebView2` event handler would run `WebView2`'s events inside that handler.
#[derive(Default)]
struct Picker {
    open: bool,
    picked: Option<String>,
}

pub struct Desktop {
    instance: String,
    /// The settings window, as an integer so a thread can take it.
    window: usize,
    picker: Arc<Mutex<Picker>>,
    /// The `rekey.exe update` this window started, and whether it checks or installs.
    updater: Mutex<Option<(&'static str, Child)>>,
}

impl Desktop {
    pub fn new(instance: String, window: HWND) -> Self {
        Self {
            instance,
            window: window as usize,
            picker: Arc::default(),
            updater: Mutex::default(),
        }
    }

    fn daemon_window(&self) -> Option<HWND> {
        let class = wide(&ipc::daemon_class(&self.instance));
        // SAFETY: `class` is NUL-terminated.
        let hwnd = unsafe {
            let hwnd = FindWindowExW(HWND_MESSAGE, null_mut(), class.as_ptr(), null());
            if hwnd.is_null() {
                FindWindowW(class.as_ptr(), null())
            } else {
                hwnd
            }
        };
        (!hwnd.is_null()).then_some(hwnd)
    }

    /// Sends a registered message to the daemon and returns its reply.
    fn send(&self, message: &str, wparam: usize) -> Option<isize> {
        let hwnd = self.daemon_window()?;
        let name = wide(message);
        // SAFETY: `name` is NUL-terminated.
        let message = unsafe { RegisterWindowMessageW(name.as_ptr()) };
        if message == 0 {
            return None;
        }
        let mut reply = 0usize;
        // SAFETY: `reply` outlives the call. SMTO_BLOCK keeps this thread from handling its
        // own messages while it waits, so the window procedure isn't entered twice.
        let sent = unsafe {
            SendMessageTimeoutW(
                hwnd,
                message,
                wparam,
                0,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                REPLY_TIMEOUT_MS,
                &raw mut reply,
            )
        };
        (sent != 0).then_some(reply.cast_signed())
    }
}

/// Whether a `rekey.exe update` helper of this instance runs. Each holds a named mutex.
fn helper_running() -> bool {
    mutex_exists(&rekey_update::helper_mutex(&ipc::instance()))
}

fn mutex_exists(name: &str) -> bool {
    let name = wide(name);
    // SAFETY: the name is NUL-terminated and outlives the call.
    let handle = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    // SAFETY: the handle came from OpenMutexW.
    unsafe { CloseHandle(handle) };
    true
}

impl System for Desktop {
    fn update(&self) -> Update {
        let mut updater = self.updater.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, child)) = updater.as_mut()
            && !matches!(child.try_wait(), Ok(None))
        {
            *updater = None;
        }
        let record = rekey_update::state::load(&rekey_update::state::path());
        let running = rekey_update::Version::parse(env!("CARGO_PKG_VERSION"));
        // The daily check, or a click in the tray, runs a helper this window didn't start.
        let busy = updater
            .as_ref()
            .map(|(job, _)| *job)
            .or_else(|| helper_running().then_some("checking"));
        Update {
            busy,
            available: running
                .and_then(|running| record.newer_than(running))
                .map(|(version, _)| version.to_string()),
            portable: record.install.as_deref() == Some("portable"),
            store: autostart::package::is_packaged(),
            manager: std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().and_then(rekey_update::Manager::detect)),
            last_check: record.last_check,
            error: record.error,
            error_kind: record.error_kind,
        }
    }

    fn start_update(&self, install: bool) -> Result<(), Text> {
        // A helper that finds another one running exits with `EXIT_BUSY`, and `update`
        // reports the other as checking until it's done.
        if self.update().busy.is_some() {
            return Err(Text::new("updates.busy"));
        }
        let job = if install { "installing" } else { "checking" };
        let exe = std::env::current_exe()
            .map_err(|e| Text::new("updates.startFailed").with("error", e))?;
        let child = Command::new(exe)
            .args(["update", if install { "install" } else { "check" }])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| Text::new("updates.startFailed").with("error", e))?;
        *self.updater.lock().unwrap_or_else(PoisonError::into_inner) = Some((job, child));
        Ok(())
    }

    fn daemon(&self) -> Daemon {
        match self
            .send(ipc::MSG_STATE, 0)
            .and_then(DaemonState::from_reply)
        {
            Some(DaemonState::Running) => Daemon::Running,
            Some(DaemonState::Paused) => Daemon::Paused,
            Some(DaemonState::PausedForExclusion) => Daemon::PausedForExclusion,
            None => Daemon::NotRunning,
        }
    }

    fn daemon_flags(&self) -> DaemonFlags {
        self.send(ipc::MSG_FLAGS, 0)
            .map(DaemonFlags::from_reply)
            .unwrap_or_default()
    }

    fn set_paused(&self, paused: bool) -> Result<(), Text> {
        self.send(ipc::MSG_PAUSE, usize::from(paused))
            .map(drop)
            .ok_or_else(|| Text::new("error.notRunning"))
    }

    fn start_daemon(&self) -> Result<(), Text> {
        let exe =
            std::env::current_exe().map_err(|e| Text::new("error.startFailed").with("error", e))?;
        Command::new(exe)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
            .map_err(|e| Text::new("error.startFailed").with("error", e))
    }

    fn autostart(&self) -> autostart::Status {
        autostart::status()
    }

    fn set_autostart(&self, on: bool) -> Result<(), Text> {
        autostart::set_enabled(on).map_err(|e| Text::new("error.autostart").with("error", e))
    }

    fn open_url(&self, url: &str) -> Result<(), Text> {
        let (verb, file) = (wide("open"), wide(url));
        // SAFETY: the strings are NUL-terminated and outlive the call.
        let result = unsafe {
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if result as usize > 32 {
            Ok(())
        } else {
            Err(Text::new("error.openLink"))
        }
    }

    fn open_file(&self, path: &Path) -> Result<(), Text> {
        let (verb, file) = (wide("open"), wide(&path.display().to_string()));
        // SAFETY: the strings are NUL-terminated and outlive the call.
        let result = unsafe {
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW returns a value above 32 on success. Without an app for .toml files
        // it fails, and Notepad opens the file instead.
        if result as usize > 32 {
            return Ok(());
        }
        Command::new("notepad.exe")
            .arg(path)
            .spawn()
            .map(drop)
            .map_err(|e| Text::new("error.openConfig").with("error", e))
    }

    fn accent(&self) -> Option<Accent> {
        accent()
    }

    fn browse(&self, labels: [String; 3]) -> Result<(), Text> {
        {
            let mut picker = self.picker.lock().unwrap_or_else(PoisonError::into_inner);
            if picker.open {
                return Err(Text::new("apps.dialogOpen"));
            }
            picker.open = true;
        }
        let (picker, window) = (Arc::clone(&self.picker), self.window);
        std::thread::spawn(move || {
            let path = pick_program(window as HWND, &labels);
            let mut state = picker.lock().unwrap_or_else(PoisonError::into_inner);
            *state = Picker {
                open: false,
                picked: path,
            };
        });
        Ok(())
    }

    fn picked(&self) -> (bool, Option<String>) {
        let mut picker = self.picker.lock().unwrap_or_else(PoisonError::into_inner);
        (picker.open, picker.picked.take())
    }

    fn powertoys(&self) -> PowerToys {
        powertoys()
    }

    fn conflicts(&self) -> Vec<Conflict> {
        let processes = processes();
        let mut conflicts = Vec::new();
        if processes
            .iter()
            .any(|(_, name)| name.eq_ignore_ascii_case("PowerToys.KeyboardManagerEngine.exe"))
        {
            conflicts.push(Conflict::PowerToys);
        }
        // A compiled script runs under its own file name, which the page names.
        let script = autohotkey_process()
            .and_then(|id| processes.iter().find(|(pid, _)| *pid == id))
            .or_else(|| {
                processes
                    .iter()
                    .find(|(_, name)| name.to_lowercase().starts_with("autohotkey"))
            });
        if let Some((_, name)) = script {
            conflicts.push(Conflict::AutoHotkey(name.clone()));
        }
        conflicts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::CreateMutexW;

    #[test]
    fn a_running_helper_is_seen_by_its_mutex() {
        let name = rekey_update::helper_mutex(&format!("desktop-test-{}", std::process::id()));
        assert!(!mutex_exists(&name));
        let wide_name = wide(&name);
        // SAFETY: the name is NUL-terminated and outlives the call.
        let handle = unsafe { CreateMutexW(null(), 0, wide_name.as_ptr()) };
        assert!(!handle.is_null());
        assert!(mutex_exists(&name));
        // SAFETY: the handle came from CreateMutexW.
        unsafe { CloseHandle(handle) };
        assert!(!mutex_exists(&name));
    }
}
