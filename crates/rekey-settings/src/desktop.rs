//! The API's view of Windows: the daemon's window, the shell, and the user's theme.

#![allow(unsafe_code)]

use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, PoisonError};

use rekey_core::ipc::{self, DaemonFlags, DaemonState};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_CANCELLED, GetLastError, HWND, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_DONTADDTORECENT, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OPENFILENAMEW,
};
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowThreadProcessId, HWND_MESSAGE, RegisterWindowMessageW,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SW_HIDE, SW_SHOWNORMAL, SendMessageTimeoutW,
};

use crate::api::{Accent, Admin, Conflict, Daemon, System};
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

/// Runs `exe` elevated with `parameters`, which shows a UAC prompt, and returns its exit
/// code or the error from starting it.
fn run_elevated(exe: &Path, parameters: &str) -> Result<u32, u32> {
    let (verb, file, parameters) = (
        wide("runas"),
        wide(&exe.display().to_string()),
        wide(parameters),
    );
    // SAFETY: the strings are NUL-terminated and outlive the calls, `info` carries its size,
    // and the process handle SEE_MASK_NOCLOSEPROCESS returns is closed here.
    unsafe {
        // ShellExecuteEx needs COM on the calling thread, which is this job's own.
        CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let mut info = SHELLEXECUTEINFOW {
            cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).unwrap_or(0),
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            lpParameters: parameters.as_ptr(),
            nShow: SW_HIDE,
            ..Default::default()
        };
        if ShellExecuteExW(&raw mut info) == 0 {
            return Err(GetLastError());
        }
        if info.hProcess.is_null() {
            return Ok(0);
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1;
        GetExitCodeProcess(info.hProcess, &raw mut code);
        CloseHandle(info.hProcess);
        Ok(code)
    }
}

/// Shows the system's Open dialog for a program and returns the chosen path.
fn pick_program(owner: HWND) -> Option<String> {
    let filter: Vec<u16> = "Programs (*.exe)\0*.exe\0All files\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title = wide("Choose an app that pauses Rekey");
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

/// The "Run as administrator" switch's state. Changing it runs on its own thread, because
/// the UAC prompt can wait for the user as long as they like.
#[derive(Default)]
struct AdminJob {
    /// Whether the task exists, read once and after each change, since reading it runs
    /// `schtasks.exe`.
    on: Option<bool>,
    pending: bool,
    error: Option<String>,
}

pub struct Desktop {
    instance: String,
    /// The settings window, as an integer so a thread can take it.
    window: usize,
    admin: Arc<Mutex<AdminJob>>,
    picker: Arc<Mutex<Picker>>,
}

impl Desktop {
    pub fn new(instance: String, window: HWND) -> Self {
        Self {
            instance,
            window: window as usize,
            admin: Arc::default(),
            picker: Arc::default(),
        }
    }

    fn daemon_window(&self) -> Option<HWND> {
        let class = wide(&ipc::daemon_class(&self.instance));
        // SAFETY: `class` is NUL-terminated. Message-only windows are only found under
        // HWND_MESSAGE, so look there first.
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

impl System for Desktop {
    fn daemon(&self) -> Daemon {
        match self
            .send(ipc::MSG_STATE, 0)
            .and_then(DaemonState::from_reply)
        {
            Some(DaemonState::Running) => Daemon::Running,
            Some(DaemonState::Paused) => Daemon::Paused,
            Some(DaemonState::PausedForGame) => Daemon::PausedForGame,
            None => Daemon::NotRunning,
        }
    }

    fn daemon_flags(&self) -> DaemonFlags {
        self.send(ipc::MSG_FLAGS, 0)
            .map(DaemonFlags::from_reply)
            .unwrap_or_default()
    }

    fn set_paused(&self, paused: bool) -> Result<(), String> {
        self.send(ipc::MSG_PAUSE, usize::from(paused))
            .map(drop)
            .ok_or_else(|| "Rekey isn't running.".to_owned())
    }

    fn start_daemon(&self) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Command::new(exe)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
            .map_err(|e| format!("Can't start Rekey: {e}"))
    }

    fn autostart(&self) -> autostart::Status {
        autostart::status()
    }

    fn set_autostart(&self, on: bool) -> Result<(), String> {
        autostart::set_enabled(on).map_err(|e| format!("Can't change the startup setting: {e}"))
    }

    fn open_file(&self, path: &Path) -> Result<(), String> {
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
            .map_err(|e| format!("Can't open the config file: {e}"))
    }

    fn accent(&self) -> Option<Accent> {
        accent()
    }

    fn admin(&self) -> Admin {
        let mut job = self.admin.lock().unwrap_or_else(PoisonError::into_inner);
        let on = *job.on.get_or_insert_with(autostart::admin_task_enabled);
        Admin {
            on,
            pending: job.pending,
            error: job.error.clone(),
        }
    }

    fn set_admin(&self, on: bool) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        {
            let mut job = self.admin.lock().unwrap_or_else(PoisonError::into_inner);
            if job.pending {
                return Err("Windows is still asking for approval.".to_owned());
            }
            job.pending = true;
            job.error = None;
        }
        // The elevated process may not get this one's environment, so a named instance goes
        // on the command line.
        let mut parameters = format!("admin-task {}", if on { "on" } else { "off" });
        if self.instance != "default" {
            parameters = format!("{parameters} \"{}\"", self.instance);
        }
        let admin = Arc::clone(&self.admin);
        std::thread::spawn(move || {
            let error = match run_elevated(&exe, &parameters) {
                Ok(0) => None,
                Ok(code) => Some(format!("Rekey couldn't change it (exit code {code}).")),
                Err(ERROR_CANCELLED) => {
                    Some("You declined the prompt, so nothing changed.".to_owned())
                }
                Err(code) => Some(format!(
                    "Windows couldn't ask for approval: {}",
                    std::io::Error::from_raw_os_error(code.cast_signed())
                )),
            };
            let on = autostart::admin_task_enabled();
            let mut job = admin.lock().unwrap_or_else(PoisonError::into_inner);
            *job = AdminJob {
                on: Some(on),
                pending: false,
                error,
            };
        });
        Ok(())
    }

    fn browse(&self) -> Result<(), String> {
        {
            let mut picker = self.picker.lock().unwrap_or_else(PoisonError::into_inner);
            if picker.open {
                return Err("The Open dialog is already open.".to_owned());
            }
            picker.open = true;
        }
        let (picker, window) = (Arc::clone(&self.picker), self.window);
        std::thread::spawn(move || {
            let path = pick_program(window as HWND);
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
