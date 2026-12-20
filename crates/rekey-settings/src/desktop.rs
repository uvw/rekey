//! The API's view of Windows: the daemon's window, the shell, and the user's theme.

#![allow(unsafe_code)]

use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};

use rekey_core::ipc::{self, DaemonState};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowThreadProcessId, HWND_MESSAGE, RegisterWindowMessageW,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SW_SHOWNORMAL, SendMessageTimeoutW,
};

use crate::api::{Accent, Conflict, Daemon, System};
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

pub struct Desktop {
    instance: String,
}

impl Desktop {
    pub fn new(instance: String) -> Self {
        Self { instance }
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
