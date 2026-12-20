//! Starting a program at normal integrity from an elevated rekey, so the settings window and
//! its `WebView2` processes don't run as administrator. It borrows the token of the shell
//! (Explorer), which runs at the user's normal integrity.

#![allow(unsafe_code)]

use crate::win;
use std::io;
use std::path::Path;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::Security::{
    DuplicateTokenEx, SecurityImpersonation, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID,
    TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary,
};
use windows_sys::Win32::System::Environment::{FreeEnvironmentStringsW, GetEnvironmentStringsW};
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessWithTokenW, OpenProcess, OpenProcessToken,
    PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

/// A handle closed when dropped.
#[derive(Debug)]
pub struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the handle came from a Windows call that opened it, and is closed once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

impl Owned {
    /// Whether the process this handle names is still running.
    pub fn running(&self) -> bool {
        // SAFETY: waiting with a zero timeout only checks the handle's state.
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT }
    }
}

fn error(doing: &str) -> io::Error {
    io::Error::other(format!("{doing}: code {}", win::last_error()))
}

/// A primary token copied from the shell's, for starting a process at normal integrity.
fn shell_token() -> io::Result<Owned> {
    let mut pid = 0u32;
    // SAFETY: GetShellWindow takes no arguments; `pid` is a valid out pointer.
    unsafe { GetWindowThreadProcessId(GetShellWindow(), &raw mut pid) };
    if pid == 0 {
        return Err(io::Error::other("no shell window"));
    }
    // SAFETY: OpenProcess returns null on failure; the handle is closed by `Owned`.
    let process = Owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) });
    if process.0.is_null() {
        return Err(error("opening the shell process"));
    }
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `token` is a valid out pointer.
    if unsafe { OpenProcessToken(process.0, TOKEN_DUPLICATE, &raw mut token) } == 0 {
        return Err(error("opening the shell's token"));
    }
    let token = Owned(token);
    let mut primary: HANDLE = std::ptr::null_mut();
    let access = TOKEN_QUERY
        | TOKEN_DUPLICATE
        | TOKEN_ASSIGN_PRIMARY
        | TOKEN_ADJUST_DEFAULT
        | TOKEN_ADJUST_SESSIONID;
    // SAFETY: `primary` is a valid out pointer.
    let ok = unsafe {
        DuplicateTokenEx(
            token.0,
            access,
            std::ptr::null(),
            SecurityImpersonation,
            TokenPrimary,
            &raw mut primary,
        )
    };
    if ok == 0 {
        return Err(error("copying the shell's token"));
    }
    Ok(Owned(primary))
}

/// Starts `exe` with `args` at normal integrity and rekey's own environment. Returns the
/// process handle.
pub fn spawn(exe: &Path, args: &str) -> io::Result<Owned> {
    let token = shell_token()?;
    let mut command_line = win::wide(format!("\"{}\" {args}", exe.display()));
    let application = win::wide(exe);
    // SAFETY: STARTUPINFOW and PROCESS_INFORMATION are plain data; all zeros is valid.
    let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
    startup.cb = u32::try_from(size_of::<STARTUPINFOW>()).unwrap_or(0);
    // SAFETY: as above.
    let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the environment block stays valid until it's freed after the call, and the
    // strings are null-terminated. Without the block, the new process would get the user's
    // default environment and lose REKEY_INSTANCE.
    let ok = unsafe {
        let environment = GetEnvironmentStringsW();
        let ok = CreateProcessWithTokenW(
            token.0,
            0,
            application.as_ptr(),
            command_line.as_mut_ptr(),
            CREATE_UNICODE_ENVIRONMENT,
            environment.cast(),
            std::ptr::null(),
            &raw const startup,
            &raw mut info,
        );
        FreeEnvironmentStringsW(environment);
        ok
    };
    if ok == 0 {
        return Err(error("starting the process at normal integrity"));
    }
    drop(Owned(info.hThread));
    Ok(Owned(info.hProcess))
}
