//! Diagnostic logging: what Rekey decided and why, when `[logging] diagnostics` is on.
//!
//! Every line comes from an [`Event`], and no event can hold a key code, scan code, or
//! character, so these lines never record what was typed. The key trace that
//! `REKEY_TRACE=1` turns on is separate and stays environment-only.

use rekey_core::{Command, Mode};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Turns diagnostics on or off, logging the change.
pub fn set(on: bool) {
    if ON.swap(on, Ordering::Relaxed) != on {
        crate::log::write(format_args!(
            "diagnostic logging {}",
            if on { "on" } else { "off" }
        ));
    }
}

/// Which rule paused the shortcuts for the app in focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseRule {
    /// The program, or its folder, is an excluded app.
    ExcludedApp,
    /// A full-screen window of a program in a game library folder.
    GameLibrary,
    /// Any full-screen window, with "Pause in any full-screen app" on.
    FullScreen,
}

/// What made the mode change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeCause {
    Pause,
    Resume,
    Focus,
}

/// What made the engine forget every held key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetCause {
    Unlock,
    DesktopSwitch,
    Resume,
    DeviceChange,
    Reinstall,
    Quit,
}

/// One diagnostic line. Add fields only for decisions, never for input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The window in focus changed. `exe` is the program's file name, without its folder.
    Focus {
        exe: String,
        full_screen: bool,
        elevated: bool,
        paused_by: Option<PauseRule>,
    },
    Mode {
        from: Mode,
        to: Mode,
        cause: ModeCause,
    },
    Reset(ResetCause),
    Command(Command),
    /// The watchdog checked the hook after raw input saw a key the hook hadn't yet.
    WatchdogCheck {
        missed: bool,
    },
    ConfigReloaded {
        groups_changed: bool,
        exclusions_changed: bool,
    },
    /// Hook callbacks in the last minute, and the slowest one.
    Latency {
        events: u64,
        slowest_us: u64,
    },
}

/// The file name of a program path.
pub fn exe_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_owned()
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Active => "active",
        Mode::Excluded => "paused for an excluded app",
        Mode::Off => "off",
        Mode::Elevated => "elevated",
    }
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Focus {
                exe,
                full_screen,
                elevated,
                paused_by,
            } => {
                let exe = if exe.is_empty() { "(unknown)" } else { exe };
                write!(f, "focus: {exe}")?;
                if *full_screen {
                    f.write_str(", full screen")?;
                }
                if *elevated {
                    f.write_str(", elevated")?;
                }
                match paused_by {
                    Some(PauseRule::ExcludedApp) => f.write_str(", excluded app pauses"),
                    Some(PauseRule::GameLibrary) => f.write_str(", game library pauses"),
                    Some(PauseRule::FullScreen) => f.write_str(", full screen pauses"),
                    None => Ok(()),
                }
            }
            Self::Mode { from, to, cause } => {
                let cause = match cause {
                    ModeCause::Pause => "paused by the user",
                    ModeCause::Resume => "resumed by the user",
                    ModeCause::Focus => "focus changed",
                };
                write!(
                    f,
                    "mode: {} -> {} ({cause})",
                    mode_name(*from),
                    mode_name(*to)
                )
            }
            Self::Reset(cause) => {
                let cause = match cause {
                    ResetCause::Unlock => "screen unlocked",
                    ResetCause::DesktopSwitch => "back from another desktop",
                    ResetCause::Resume => "resumed from sleep",
                    ResetCause::DeviceChange => "keyboard connected or removed",
                    ResetCause::Reinstall => "hook installed again",
                    ResetCause::Quit => "quitting",
                };
                write!(f, "keys reset: {cause}")
            }
            Self::Command(command) => write!(f, "command: {command:?}"),
            Self::WatchdogCheck { missed } => write!(
                f,
                "watchdog: {}",
                if *missed {
                    "the hook missed keys"
                } else {
                    "the hook is fine"
                }
            ),
            Self::ConfigReloaded {
                groups_changed,
                exclusions_changed,
            } => write!(
                f,
                "config reloaded: shortcuts {}, exclusions {}",
                if *groups_changed {
                    "changed"
                } else {
                    "unchanged"
                },
                if *exclusions_changed {
                    "changed"
                } else {
                    "unchanged"
                }
            ),
            Self::Latency { events, slowest_us } => write!(
                f,
                "hook: {events} events in the last minute, slowest {}.{:02} ms",
                slowest_us / 1000,
                slowest_us % 1000 / 10
            ),
        }
    }
}

/// Logs `event` when diagnostics are on.
pub fn note(event: &Event) {
    if enabled() && logged(event) {
        crate::log::write(format_args!("diag: {event}"));
    }
}

/// Whether an event goes in the log. A language switch is left out: Caps Lock fires one on
/// every tap, so their times would show when the user typed in which language.
fn logged(event: &Event) -> bool {
    !matches!(event, Event::Command(Command::SwitchLanguage))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_event() -> Vec<Event> {
        vec![
            Event::Focus {
                exe: "cs2.exe".into(),
                full_screen: true,
                elevated: false,
                paused_by: Some(PauseRule::GameLibrary),
            },
            Event::Focus {
                exe: String::new(),
                full_screen: false,
                elevated: true,
                paused_by: None,
            },
            Event::Mode {
                from: Mode::Active,
                to: Mode::Excluded,
                cause: ModeCause::Focus,
            },
            Event::Reset(ResetCause::DesktopSwitch),
            Event::Command(Command::Lock),
            Event::WatchdogCheck { missed: true },
            Event::ConfigReloaded {
                groups_changed: true,
                exclusions_changed: false,
            },
            Event::Latency {
                events: 1234,
                slowest_us: 1_520,
            },
        ]
    }

    #[test]
    fn lines_describe_decisions() {
        let lines: Vec<String> = every_event().iter().map(ToString::to_string).collect();
        assert_eq!(
            lines,
            [
                "focus: cs2.exe, full screen, game library pauses",
                "focus: (unknown), elevated",
                "mode: active -> paused for an excluded app (focus changed)",
                "keys reset: back from another desktop",
                "command: Lock",
                "watchdog: the hook missed keys",
                "config reloaded: shortcuts changed, exclusions unchanged",
                "hook: 1234 events in the last minute, slowest 1.52 ms",
            ]
        );
    }

    #[test]
    fn language_switches_stay_out_of_the_log() {
        assert!(!logged(&Event::Command(Command::SwitchLanguage)));
        assert!(logged(&Event::Command(Command::Lock)));
        assert!(every_event().iter().all(logged));
    }

    /// The only text a caller can put in a line is a program's file name. Everything else is
    /// an enum the line renders as fixed words, so no key or character can reach the log.
    #[test]
    fn no_line_carries_input() {
        for event in every_event() {
            let line = event.to_string();
            for word in ["vk", "scan", "key ", "char"] {
                assert!(!line.contains(word), "{line}");
            }
        }
    }

    #[test]
    fn exe_names_drop_the_folder() {
        assert_eq!(exe_name(r"C:\Games\steamapps\common\X\x.exe"), "x.exe");
        assert_eq!(exe_name("x.exe"), "x.exe");
        assert_eq!(exe_name(""), "");
    }
}
