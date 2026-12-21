//! The input language hot key set in Windows' "Input language hot keys" dialog.

#![allow(unsafe_code)]

use crate::win::wide;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};

/// The chord that switches the input language, as the `Toggle` key stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    AltShift,
    CtrlShift,
    None,
}

impl Toggle {
    /// `Language Hotkey` wins over the older `Hotkey`. With neither set, Windows uses its
    /// default, Left Alt+Shift. "3" means no hot key, and "4" is the grave accent that only
    /// Thai layouts use, which Rekey can't send.
    pub fn parse(language_hotkey: Option<&str>, hotkey: Option<&str>) -> Self {
        match language_hotkey.or(hotkey).map(str::trim) {
            None | Some("1") => Self::AltShift,
            Some("2") => Self::CtrlShift,
            Some(_) => Self::None,
        }
    }

    pub fn read() -> Self {
        Self::parse(
            read_value("Language Hotkey").as_deref(),
            read_value("Hotkey").as_deref(),
        )
    }

    pub fn hotkey(self) -> rekey_core::engine::LangHotkey {
        use rekey_core::engine::LangHotkey;
        match self {
            Self::AltShift => LangHotkey::AltShift,
            Self::CtrlShift => LangHotkey::CtrlShift,
            Self::None => LangHotkey::None,
        }
    }
}

fn read_value(name: &str) -> Option<String> {
    let key = wide(r"Keyboard Layout\Toggle");
    let name = wide(name);
    let mut buffer = [0u16; 16];
    let mut size = u32::try_from(size_of_val(&buffer)).unwrap_or(0);
    // SAFETY: the strings are null-terminated, and `size` holds the buffer's length in bytes.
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
    let units = (size as usize / 2).min(buffer.len());
    let text = String::from_utf16_lossy(&buffer[..units]);
    Some(text.trim_end_matches('\0').to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_map_to_chords() {
        assert_eq!(Toggle::parse(Some("1"), None), Toggle::AltShift);
        assert_eq!(Toggle::parse(Some("2"), None), Toggle::CtrlShift);
        assert_eq!(Toggle::parse(Some("3"), None), Toggle::None);
        assert_eq!(Toggle::parse(Some("4"), None), Toggle::None);
        assert_eq!(Toggle::parse(Some(""), None), Toggle::None);
    }

    #[test]
    fn missing_values_mean_the_windows_default() {
        assert_eq!(Toggle::parse(None, None), Toggle::AltShift);
    }

    #[test]
    fn language_hotkey_wins_over_hotkey() {
        assert_eq!(Toggle::parse(Some("3"), Some("1")), Toggle::None);
        assert_eq!(Toggle::parse(None, Some("2")), Toggle::CtrlShift);
    }

    #[test]
    fn reads_without_failing() {
        let _ = Toggle::read();
    }
}
