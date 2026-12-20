//! The input language hot key from `HKCU\Keyboard Layout\Toggle`, which decides what rekey sends
//! for `CapsLock`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LangHotkey {
    CtrlShift,
    AltShift,
    None,
}

impl LangHotkey {
    /// Reads the `Language Hotkey` and `Hotkey` values the way the daemon does: the first wins,
    /// "1" is left Alt+Shift, "2" is Ctrl+Shift, and anything else means no hot key. With
    /// neither value set, Windows uses left Alt+Shift.
    pub fn parse(language_hotkey: Option<&str>, hotkey: Option<&str>) -> Self {
        match language_hotkey.or(hotkey).map(str::trim) {
            None | Some("1") => Self::AltShift,
            Some("2") => Self::CtrlShift,
            _ => Self::None,
        }
    }

    pub fn engine(self) -> rekey_core::LangHotkey {
        match self {
            Self::CtrlShift => rekey_core::LangHotkey::CtrlShift,
            Self::AltShift => rekey_core::LangHotkey::AltShift,
            Self::None => rekey_core::LangHotkey::None,
        }
    }

    /// What a `CapsLock` press should produce: the stream rekey sends, and the dry-run command
    /// it logs instead when no hot key is set.
    pub fn switch(self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::CtrlShift => ("s+LCtrl s+LShift s-LShift s-LCtrl", None),
            Self::AltShift => ("s+LAlt s+LShift s-LShift s+Dummy s-Dummy s-LAlt", None),
            Self::None => ("", Some("SwitchLanguage")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_map_to_chords() {
        assert_eq!(LangHotkey::parse(Some("1"), None), LangHotkey::AltShift);
        assert_eq!(LangHotkey::parse(Some(" 2 "), None), LangHotkey::CtrlShift);
        assert_eq!(LangHotkey::parse(Some("3"), None), LangHotkey::None);
        assert_eq!(LangHotkey::parse(Some("4"), None), LangHotkey::None);
        assert_eq!(LangHotkey::parse(None, None), LangHotkey::AltShift);
    }

    #[test]
    fn language_hotkey_wins_over_hotkey() {
        assert_eq!(LangHotkey::parse(Some("3"), Some("1")), LangHotkey::None);
        assert_eq!(LangHotkey::parse(None, Some("2")), LangHotkey::CtrlShift);
    }
}
