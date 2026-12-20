//! Small Win32 helpers the other modules share.

#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, GetLastError, HWND, SYSTEMTIME};
use windows_sys::Win32::Graphics::Gdi::{COLOR_WINDOWTEXT, GetSysColor};
use windows_sys::Win32::System::Environment::SetEnvironmentVariableW;
use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
    ProcessPowerThrottling, SetProcessInformation,
};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, MB_ICONERROR, MB_OK, MSG, MessageBoxW, PM_REMOVE, PeekMessageW,
    RegisterWindowMessageW, SPI_GETHIGHCONTRAST, SystemParametersInfoW, WM_QUIT,
};

/// A null-terminated UTF-16 copy of `text`.
pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(Some(0)).collect()
}

/// Copies `text` into a fixed UTF-16 buffer, cut to fit and null-terminated.
pub fn copy_wide<const N: usize>(text: &str, buffer: &mut [u16; N]) {
    let mut units = text.encode_utf16().take(N - 1).collect::<Vec<_>>();
    units.push(0);
    buffer[..units.len()].copy_from_slice(&units);
}

pub fn last_error() -> u32 {
    // SAFETY: GetLastError only reads the calling thread's error value.
    unsafe { GetLastError() }
}

pub fn register_message(name: &str) -> u32 {
    let name = wide(name);
    // SAFETY: `name` is null-terminated and outlives the call.
    unsafe { RegisterWindowMessageW(name.as_ptr()) }
}

pub fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    // SAFETY: the buffer length passed matches the buffer.
    let len = unsafe { GetClassNameW(hwnd, buffer.as_mut_ptr(), 256) };
    String::from_utf16_lossy(&buffer[..usize::try_from(len).unwrap_or(0)])
}

/// Shows an error in a message box titled "Rekey" and waits for the user to close it.
pub fn show_error(text: &str) {
    let text = wide(text);
    let title = wide("Rekey");
    // A window that closed on the way to this error leaves WM_QUIT queued, and a message box
    // returns at once when it finds one.
    // SAFETY: MSG is plain data, and PeekMessageW only fills it.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        PeekMessageW(
            &raw mut msg,
            std::ptr::null_mut(),
            WM_QUIT,
            WM_QUIT,
            PM_REMOVE,
        );
    }
    // SAFETY: both strings are null-terminated and outlive the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        )
    };
}

/// The high contrast theme's text color as `0x00RRGGBB`, while high contrast is on.
pub fn high_contrast_text() -> Option<u32> {
    // SAFETY: HIGHCONTRASTW is plain data; SystemParametersInfoW fills it given its size.
    let on = unsafe {
        let mut contrast: HIGHCONTRASTW = std::mem::zeroed();
        contrast.cbSize = u32::try_from(size_of::<HIGHCONTRASTW>()).unwrap_or(0);
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&raw mut contrast).cast(),
            0,
        ) != 0
            && contrast.dwFlags & HCF_HIGHCONTRASTON != 0
    };
    if !on {
        return None;
    }
    // SAFETY: GetSysColor only reads a value.
    let bgr = unsafe { GetSysColor(COLOR_WINDOWTEXT) };
    Some(((bgr & 0xFF) << 16) | (bgr & 0xFF00) | ((bgr >> 16) & 0xFF))
}

/// Asks Windows not to slow rekey down to save power, which would delay the hook.
pub fn opt_out_of_power_throttling() {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    // SAFETY: the pointer and size describe `state`.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const state).cast(),
            u32::try_from(size_of::<PROCESS_POWER_THROTTLING_STATE>()).unwrap_or(0),
        );
    }
}

/// Makes Windows look for DLLs only beside rekey.exe and in System32, never in the current
/// folder or on PATH.
pub fn harden_dll_search() {
    // SAFETY: SetDefaultDllDirectories only takes flags.
    unsafe {
        SetDefaultDllDirectories(
            LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
    }
}

/// Sets an environment variable for this process.
pub fn set_env(name: &str, value: &str) {
    let name = wide(name);
    let value = wide(value);
    // SAFETY: both strings are null-terminated and outlive the call.
    unsafe { SetEnvironmentVariableW(name.as_ptr(), value.as_ptr()) };
}

/// A DWORD value under `HKEY_CURRENT_USER`.
pub fn user_dword(key: &str, name: &str) -> Option<u32> {
    let key = wide(key);
    let name = wide(name);
    let mut value = 0u32;
    let mut size = 4u32;
    // SAFETY: the strings are null-terminated, and `size` holds `value`'s size in bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &raw mut size,
        )
    };
    (status == ERROR_SUCCESS).then_some(value)
}

/// The local time as `2026-12-19 14:03:07.120`.
pub fn local_time() -> String {
    let mut time = SYSTEMTIME {
        wYear: 0,
        wMonth: 0,
        wDayOfWeek: 0,
        wDay: 0,
        wHour: 0,
        wMinute: 0,
        wSecond: 0,
        wMilliseconds: 0,
    };
    // SAFETY: GetLocalTime fills the struct it's given.
    unsafe { GetLocalTime(&raw mut time) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        time.wYear,
        time.wMonth,
        time.wDay,
        time.wHour,
        time.wMinute,
        time.wSecond,
        time.wMilliseconds
    )
}

pub fn low_word(value: isize) -> u32 {
    #[allow(clippy::cast_possible_truncation)]
    u32::from(value.cast_unsigned() as u16)
}

/// The signed x and y packed into a message parameter, as `GET_X_LPARAM` and `GET_Y_LPARAM` read them.
pub fn point_from(value: usize) -> (i32, i32) {
    #[allow(clippy::cast_possible_truncation)]
    let (x, y) = (value as u16, (value >> 16) as u16);
    (i32::from(x.cast_signed()), i32::from(y.cast_signed()))
}

/// Printing from a program built for the windows subsystem, which starts with no console.
pub mod console {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };

    /// Prints a line to the console rekey was started from, or to redirected output.
    pub fn print(line: &str) {
        // SAFETY: both calls only look up or attach the parent's console.
        unsafe {
            if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
                AttachConsole(ATTACH_PARENT_PROCESS);
            }
        }
        println!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_wide_cuts_and_terminates() {
        let mut buffer = [7u16; 4];
        copy_wide("rekey", &mut buffer);
        assert_eq!(
            buffer,
            [u16::from(b'r'), u16::from(b'e'), u16::from(b'k'), 0]
        );
    }

    #[test]
    fn points_keep_their_sign() {
        assert_eq!(point_from(0x0020_FFF6), (-10, 32));
    }
}
