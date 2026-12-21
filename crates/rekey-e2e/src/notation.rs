//! The text form of key events in the case table and the report.
//!
//! `+LWin` presses a key and `-LWin` releases it. An `o` prefix on a step injects it as
//! another program would, rather than as typing. In a recorded stream a `p` prefix marks an
//! event rekey passed through, `s` one rekey sent, `o` one the harness sent as another program
//! that rekey passed through, and `?` one from outside the harness.

use rekey_core::keys::{self, letter};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Input {
    Key(u16),
    /// The left mouse button.
    Click,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Passed,
    Sent,
    /// The harness sent it as another program, and rekey passed it through.
    Program,
    Other,
}

/// A press or release the harness injects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub input: Input,
    pub down: bool,
    /// Injected as another program, rather than as typing.
    pub program: bool,
}

/// A press or release the harness's hook recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub input: Input,
    pub down: bool,
    pub origin: Origin,
}

const NAMES: &[(&str, u16)] = &[
    ("LWin", keys::LWIN),
    ("RWin", keys::RWIN),
    ("LCtrl", keys::LCONTROL),
    ("RCtrl", keys::RCONTROL),
    ("LShift", keys::LSHIFT),
    ("RShift", keys::RSHIFT),
    ("LAlt", keys::LMENU),
    ("RAlt", keys::RMENU),
    ("Caps", keys::CAPITAL),
    ("Tab", keys::TAB),
    ("Space", keys::SPACE),
    ("Back", keys::BACK),
    ("Del", keys::DELETE),
    ("Enter", keys::RETURN),
    ("Esc", keys::ESCAPE),
    ("Left", keys::LEFT),
    ("Right", keys::RIGHT),
    ("Up", keys::UP),
    ("Down", keys::DOWN),
    ("Home", keys::HOME),
    ("End", keys::END),
    ("F4", keys::F4),
    ("F11", keys::F11),
    ("PrtScn", keys::SNAPSHOT),
    ("Grave", keys::OEM_3),
    ("LBracket", keys::OEM_4),
    ("RBracket", keys::OEM_6),
    ("Period", keys::OEM_PERIOD),
    ("Dummy", keys::DUMMY),
];

fn parse_input(name: &str) -> Result<Input, String> {
    if name == "Click" {
        return Ok(Input::Click);
    }
    if let Some((_, vk)) = NAMES.iter().find(|(known, _)| *known == name) {
        return Ok(Input::Key(*vk));
    }
    let mut chars = name.chars();
    if let (Some(c @ ('A'..='Z' | '0'..='9')), None) = (chars.next(), chars.next()) {
        return Ok(Input::Key(letter(c)));
    }
    name.strip_prefix("0x")
        .and_then(|hex| u16::from_str_radix(hex, 16).ok())
        .map(Input::Key)
        .ok_or_else(|| format!("unknown key `{name}`"))
}

impl fmt::Display for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let vk = match *self {
            Self::Click => return f.write_str("Click"),
            Self::Key(vk) => vk,
        };
        if let Some((name, _)) = NAMES.iter().find(|(_, code)| *code == vk) {
            f.write_str(name)
        } else if let Some(c) =
            char::from_u32(vk.into()).filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            write!(f, "{c}")
        } else {
            write!(f, "0x{vk:02X}")
        }
    }
}

fn parse_press(token: &str) -> Result<(Input, bool), String> {
    let down = match token.chars().next() {
        Some('+') => true,
        Some('-') => false,
        _ => return Err(format!("`{token}` needs a + or - in front")),
    };
    Ok((parse_input(&token[1..])?, down))
}

/// Parses injected steps such as `+LWin +C -C -LWin` or `o+LWin o+Tab o-Tab o-LWin`.
pub fn parse_steps(text: &str) -> Result<Vec<Step>, String> {
    text.split_whitespace()
        .map(|token| {
            let (program, press) = match token.strip_prefix('o') {
                Some(press) => (true, press),
                None => (false, token),
            };
            parse_press(press).map(|(input, down)| Step {
                input,
                down,
                program,
            })
        })
        .collect()
}

/// Parses a recorded stream such as `s+LCtrl s+C p-C`.
pub fn parse_events(text: &str) -> Result<Vec<Event>, String> {
    text.split_whitespace()
        .map(|token| {
            let origin = match token.chars().next() {
                Some('p') => Origin::Passed,
                Some('s') => Origin::Sent,
                Some('o') => Origin::Program,
                Some('?') => Origin::Other,
                _ => return Err(format!("`{token}` needs a p, s, o, or ? in front")),
            };
            let (input, down) = parse_press(&token[1..])?;
            Ok(Event {
                input,
                down,
                origin,
            })
        })
        .collect()
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let origin = match self.origin {
            Origin::Passed => 'p',
            Origin::Sent => 's',
            Origin::Program => 'o',
            Origin::Other => '?',
        };
        let sign = if self.down { '+' } else { '-' };
        write!(f, "{origin}{sign}{}", self.input)
    }
}

/// Formats a stream the way the case table writes it.
pub fn show(events: &[Event]) -> String {
    if events.is_empty() {
        return "(nothing)".to_owned();
    }
    events
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_parse() {
        let steps = parse_steps("+LWin +C -C -LWin +Click o+Tab").unwrap();
        assert_eq!(steps.len(), 6);
        assert_eq!(
            steps[0],
            Step {
                input: Input::Key(keys::LWIN),
                down: true,
                program: false
            }
        );
        assert_eq!(
            steps[2],
            Step {
                input: Input::Key(letter('C')),
                down: false,
                program: false
            }
        );
        assert_eq!(
            steps[4],
            Step {
                input: Input::Click,
                down: true,
                program: false
            }
        );
        assert_eq!(
            steps[5],
            Step {
                input: Input::Key(keys::TAB),
                down: true,
                program: true
            }
        );
    }

    #[test]
    fn events_round_trip() {
        let text = "p+LShift s+LCtrl s+T s-T p-LShift s-LCtrl s+Dummy ?-0x07 s+Click s+3 o+Tab";
        assert_eq!(show(&parse_events(text).unwrap()), text);
    }

    #[test]
    fn bad_tokens_are_errors() {
        assert!(parse_steps("LWin").is_err());
        assert!(parse_steps("+Nope").is_err());
        assert!(parse_steps("oLWin").is_err());
        assert!(parse_events("+C").is_err());
        assert!(parse_events("x+C").is_err());
    }

    #[test]
    fn empty_stream_shows_as_nothing() {
        assert_eq!(show(&[]), "(nothing)");
        assert_eq!(parse_events("").unwrap(), []);
    }
}
