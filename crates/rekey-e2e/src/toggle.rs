//! `--alt-shift` sets Windows' input language hot key to left Alt+Shift for one run, and puts
//! the person's own values back afterwards.
//!
//! The previous values go to a backup file before anything changes, so a run that dies before
//! it can restore them gets them restored at the start of the next run.

use crate::win;
use std::path::PathBuf;

/// The values under `HKCU\Keyboard Layout\Toggle` that pick the hot key.
pub const NAMES: [&str; 2] = ["Language Hotkey", "Hotkey"];
const ALT_SHIFT: &str = "1";

/// Each value's previous contents, or `None` where the value didn't exist.
pub type Saved = Vec<(String, Option<String>)>;

/// One line per value: `name=contents`, or the bare name when the value didn't exist.
pub fn serialize(saved: &Saved) -> String {
    saved
        .iter()
        .map(|(name, value)| match value {
            Some(value) => format!("{name}={value}\n"),
            None => format!("{name}\n"),
        })
        .collect()
}

pub fn parse(text: &str) -> Saved {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| match line.split_once('=') {
            Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
            None => (line.to_owned(), None),
        })
        .collect()
}

fn backup_file() -> PathBuf {
    std::env::temp_dir().join("rekey-e2e-toggle-backup.txt")
}

fn apply(saved: &Saved) -> Result<(), String> {
    for (name, value) in saved {
        win::set_toggle_value(name, value.as_deref())?;
    }
    win::reload_lang_toggle();
    Ok(())
}

/// Puts back values a run that died left behind. Returns what it restored.
pub fn restore_leftover() -> Result<Option<Saved>, String> {
    let Ok(text) = std::fs::read_to_string(backup_file()) else {
        return Ok(None);
    };
    let saved = parse(&text);
    apply(&saved)?;
    let _ = std::fs::remove_file(backup_file());
    Ok(Some(saved))
}

/// Left Alt+Shift as the hot key while this lives; the previous values come back on drop.
#[derive(Debug)]
pub struct AltShift {
    saved: Saved,
}

impl AltShift {
    pub fn set() -> Result<Self, String> {
        let saved: Saved = NAMES
            .iter()
            .map(|name| ((*name).to_owned(), win::toggle_value(name)))
            .collect();
        std::fs::write(backup_file(), serialize(&saved))
            .map_err(|error| format!("couldn't back up the hot key: {error}"))?;
        let guard = Self { saved };
        let alt_shift: Saved = NAMES
            .iter()
            .map(|name| ((*name).to_owned(), Some(ALT_SHIFT.to_owned())))
            .collect();
        apply(&alt_shift)?;
        Ok(guard)
    }

    pub fn saved(&self) -> &Saved {
        &self.saved
    }
}

impl Drop for AltShift {
    fn drop(&mut self) {
        match apply(&self.saved) {
            Ok(()) => {
                let _ = std::fs::remove_file(backup_file());
            }
            Err(error) => eprintln!(
                "couldn't restore the input language hot key ({error}); the next run retries \
                 from {}",
                backup_file().display()
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_round_trips() {
        let saved: Saved = vec![
            ("Language Hotkey".to_owned(), Some("2".to_owned())),
            ("Hotkey".to_owned(), None),
        ];
        let text = serialize(&saved);
        assert_eq!(text, "Language Hotkey=2\nHotkey\n");
        assert_eq!(parse(&text), saved);
        assert_eq!(
            parse("Language Hotkey=\n"),
            [("Language Hotkey".to_owned(), Some(String::new()))]
        );
        assert_eq!(parse(""), Saved::new());
    }
}
