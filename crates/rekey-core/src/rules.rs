//! The shortcut tables from the design: what a key means with Cmd or Option held.

use crate::config::Groups;
use crate::keys::{self, letter};
use crate::mods::Mods;

/// A key pressed with modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub mods: Mods,
    pub vk: u16,
}

pub const fn chord(mods: Mods, vk: u16) -> Chord {
    Chord { mods, vk }
}

/// Work the Windows side does instead of sending keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Lock,
    /// Minimize the window in focus.
    Minimize,
    /// Activate the next window of the program in focus.
    NextAppWindow,
    /// Switch the input language without a hot key.
    SwitchLanguage,
    /// Install or remove the mouse hook that turns Cmd+click into Ctrl+click.
    MouseHook(bool),
}

/// What a key press turns into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Hold the chord's key with exactly its modifiers.
    Chord(Chord),
    /// Tap each chord in turn.
    Sequence(&'static [Chord]),
    Command(Command),
    /// Swallow the key.
    Nothing,
    /// The key with the modifiers physically held, as if rekey weren't running.
    AsIs,
}

/// The program in focus, where it changes a shortcut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum App {
    #[default]
    Other,
    Explorer,
    Terminal,
}

/// The other modifiers physically held alongside Cmd.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Held {
    pub ctrl: bool,
    pub shift: bool,
    pub option: bool,
}

const DELETE_TO_LINE_START: &[Chord] = &[
    chord(Mods::SHIFT, keys::HOME),
    chord(Mods::NONE, keys::BACK),
];
const DELETE_TO_LINE_END: &[Chord] = &[
    chord(Mods::SHIFT, keys::END),
    chord(Mods::NONE, keys::DELETE),
];

#[allow(clippy::unnecessary_wraps)]
fn to(mods: Mods, vk: u16) -> Option<Target> {
    Some(Target::Chord(chord(mods, vk)))
}

/// What `vk` means with Cmd held.
pub fn cmd_target(vk: u16, held: Held, app: App, groups: &Groups) -> Target {
    let shift = Mods::when(held.shift, Mods::SHIFT);
    let found = if held.ctrl {
        ctrl_cmd(vk, held, groups)
    } else if held.option {
        option_cmd(vk, shift, groups)
    } else {
        app_cmd(vk, held, app, groups)
            .or_else(|| system_cmd(vk, held, groups))
            .or_else(|| apps_cmd(vk, held, groups))
            .or_else(|| text_cmd(vk, held, groups))
            // Ctrl+Esc opens the Start menu, which Cmd never does.
            .or_else(|| (vk == keys::ESCAPE && !held.shift).then_some(Target::Nothing))
            .or_else(|| {
                groups
                    .cmd_as_ctrl
                    .then_some(Target::Chord(chord(Mods::CTRL | shift, vk)))
            })
    };
    found.unwrap_or(Target::Nothing)
}

fn ctrl_cmd(vk: u16, held: Held, groups: &Groups) -> Option<Target> {
    if groups.system {
        match vk {
            v if v == letter('Q') => return Some(Target::Command(Command::Lock)),
            v if v == letter('F') => return to(Mods::NONE, keys::F11),
            keys::SPACE => return to(Mods::WIN, keys::OEM_PERIOD),
            _ => {}
        }
    }
    // Win+F11 and Win+G open the Xbox full screen experience and the Game Bar.
    if vk == keys::F11 || vk == letter('G') {
        return Some(Target::Nothing);
    }
    let mods = Mods::WIN | Mods::when(held.shift, Mods::SHIFT) | Mods::when(held.option, Mods::ALT);
    groups
        .win_key_chord
        .then_some(Target::Chord(chord(mods, vk)))
}

fn option_cmd(vk: u16, shift: Mods, groups: &Groups) -> Option<Target> {
    if groups.system && (vk == keys::ESCAPE || vk == letter('I') || vk == letter('J')) {
        return to(Mods::CTRL | Mods::SHIFT, vk);
    }
    groups
        .cmd_as_ctrl
        .then_some(Target::Chord(chord(Mods::CTRL | Mods::ALT | shift, vk)))
}

fn app_cmd(vk: u16, held: Held, app: App, groups: &Groups) -> Option<Target> {
    if held.shift {
        return None;
    }
    match app {
        App::Explorer if groups.finder_keys => match vk {
            keys::UP => to(Mods::ALT, keys::UP),
            keys::DOWN => to(Mods::NONE, keys::RETURN),
            keys::BACK => to(Mods::NONE, keys::DELETE),
            v if v == letter('I') => to(Mods::ALT, keys::RETURN),
            _ => None,
        },
        App::Terminal if groups.terminal_copy && (vk == letter('C') || vk == letter('V')) => {
            to(Mods::CTRL | Mods::SHIFT, vk)
        }
        _ => None,
    }
}

fn system_cmd(vk: u16, held: Held, groups: &Groups) -> Option<Target> {
    if !groups.system || !held.shift {
        return None;
    }
    match vk {
        keys::KEY_3 => to(Mods::WIN, keys::SNAPSHOT),
        keys::KEY_4 | keys::KEY_5 => to(Mods::WIN | Mods::SHIFT, letter('S')),
        _ => None,
    }
}

fn apps_cmd(vk: u16, held: Held, groups: &Groups) -> Option<Target> {
    if !groups.apps_windows {
        return None;
    }
    let shift = Mods::when(held.shift, Mods::SHIFT);
    match vk {
        keys::TAB => to(Mods::ALT | shift, keys::TAB),
        keys::OEM_4 if held.shift => to(Mods::CTRL | Mods::SHIFT, keys::TAB),
        keys::OEM_6 if held.shift => to(Mods::CTRL, keys::TAB),
        _ if held.shift => None,
        keys::OEM_4 => to(Mods::ALT, keys::LEFT),
        keys::OEM_6 => to(Mods::ALT, keys::RIGHT),
        keys::OEM_3 => Some(Target::Command(Command::NextAppWindow)),
        keys::SPACE => to(Mods::WIN, letter('S')),
        v if v == letter('Q') => to(Mods::ALT, keys::F4),
        v if v == letter('H') || v == letter('M') => Some(Target::Command(Command::Minimize)),
        _ => None,
    }
}

fn text_cmd(vk: u16, held: Held, groups: &Groups) -> Option<Target> {
    if !groups.text_navigation {
        return None;
    }
    let shift = Mods::when(held.shift, Mods::SHIFT);
    match vk {
        keys::LEFT => to(shift, keys::HOME),
        keys::RIGHT => to(shift, keys::END),
        keys::UP => to(Mods::CTRL | shift, keys::HOME),
        keys::DOWN => to(Mods::CTRL | shift, keys::END),
        keys::BACK if !held.shift => Some(Target::Sequence(DELETE_TO_LINE_START)),
        keys::DELETE if !held.shift => Some(Target::Sequence(DELETE_TO_LINE_END)),
        _ => None,
    }
}

/// What `vk` means with left Option held and neither Cmd nor Ctrl.
pub fn option_target(vk: u16, shift: bool, groups: &Groups) -> Target {
    let shift_mod = Mods::when(shift, Mods::SHIFT);
    if groups.text_navigation {
        match vk {
            keys::LEFT | keys::RIGHT | keys::BACK | keys::DELETE => {
                return Target::Chord(chord(Mods::CTRL | shift_mod, vk));
            }
            keys::UP | keys::DOWN if shift => {
                return Target::Chord(chord(Mods::CTRL | Mods::SHIFT, vk));
            }
            _ => {}
        }
    }
    if groups.typography && keys::is_character_key(vk) {
        return Target::Chord(chord(Mods::ALTGR | shift_mod, vk));
    }
    Target::AsIs
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Held = Held {
        ctrl: false,
        shift: false,
        option: false,
    };
    const SHIFT: Held = Held {
        shift: true,
        ..PLAIN
    };
    const CTRL: Held = Held {
        ctrl: true,
        ..PLAIN
    };
    const OPTION: Held = Held {
        option: true,
        ..PLAIN
    };

    fn cmd(vk: u16, held: Held) -> Target {
        cmd_target(vk, held, App::Other, &Groups::default())
    }

    fn chord_to(mods: Mods, vk: u16) -> Target {
        Target::Chord(chord(mods, vk))
    }

    #[test]
    fn cmd_letters_become_ctrl() {
        for c in ['A', 'C', 'R', 'L', 'T', 'Z'] {
            assert_eq!(
                cmd(letter(c), PLAIN),
                chord_to(Mods::CTRL, letter(c)),
                "{c}"
            );
        }
        assert_eq!(
            cmd(letter('T'), SHIFT),
            chord_to(Mods::CTRL | Mods::SHIFT, letter('T'))
        );
        assert_eq!(cmd(0x31, PLAIN), chord_to(Mods::CTRL, 0x31));
    }

    #[test]
    fn cmd_table_rows() {
        let rows = [
            (letter('Q'), PLAIN, chord_to(Mods::ALT, keys::F4)),
            (keys::TAB, PLAIN, chord_to(Mods::ALT, keys::TAB)),
            (
                keys::TAB,
                SHIFT,
                chord_to(Mods::ALT | Mods::SHIFT, keys::TAB),
            ),
            (keys::OEM_3, PLAIN, Target::Command(Command::NextAppWindow)),
            (letter('H'), PLAIN, Target::Command(Command::Minimize)),
            (letter('M'), PLAIN, Target::Command(Command::Minimize)),
            (keys::SPACE, PLAIN, chord_to(Mods::WIN, letter('S'))),
            (keys::LEFT, PLAIN, chord_to(Mods::NONE, keys::HOME)),
            (keys::RIGHT, SHIFT, chord_to(Mods::SHIFT, keys::END)),
            (keys::UP, PLAIN, chord_to(Mods::CTRL, keys::HOME)),
            (
                keys::DOWN,
                SHIFT,
                chord_to(Mods::CTRL | Mods::SHIFT, keys::END),
            ),
            (keys::BACK, PLAIN, Target::Sequence(DELETE_TO_LINE_START)),
            (keys::DELETE, PLAIN, Target::Sequence(DELETE_TO_LINE_END)),
            (keys::OEM_4, PLAIN, chord_to(Mods::ALT, keys::LEFT)),
            (keys::OEM_6, PLAIN, chord_to(Mods::ALT, keys::RIGHT)),
            (
                keys::OEM_4,
                SHIFT,
                chord_to(Mods::CTRL | Mods::SHIFT, keys::TAB),
            ),
            (keys::OEM_6, SHIFT, chord_to(Mods::CTRL, keys::TAB)),
            (
                letter('I'),
                OPTION,
                chord_to(Mods::CTRL | Mods::SHIFT, letter('I')),
            ),
            (
                keys::ESCAPE,
                OPTION,
                chord_to(Mods::CTRL | Mods::SHIFT, keys::ESCAPE),
            ),
            (
                letter('K'),
                OPTION,
                chord_to(Mods::CTRL | Mods::ALT, letter('K')),
            ),
            (keys::KEY_3, SHIFT, chord_to(Mods::WIN, keys::SNAPSHOT)),
            (
                keys::KEY_4,
                SHIFT,
                chord_to(Mods::WIN | Mods::SHIFT, letter('S')),
            ),
            (
                keys::KEY_5,
                SHIFT,
                chord_to(Mods::WIN | Mods::SHIFT, letter('S')),
            ),
            (letter('Q'), CTRL, Target::Command(Command::Lock)),
            (letter('F'), CTRL, chord_to(Mods::NONE, keys::F11)),
            (keys::F11, CTRL, Target::Nothing),
            (letter('G'), CTRL, Target::Nothing),
            (keys::ESCAPE, PLAIN, Target::Nothing),
            (
                keys::ESCAPE,
                SHIFT,
                chord_to(Mods::CTRL | Mods::SHIFT, keys::ESCAPE),
            ),
            (keys::SPACE, CTRL, chord_to(Mods::WIN, keys::OEM_PERIOD)),
            (letter('R'), CTRL, chord_to(Mods::WIN, letter('R'))),
            (keys::LEFT, CTRL, chord_to(Mods::WIN, keys::LEFT)),
        ];
        for (vk, held, want) in rows {
            assert_eq!(cmd(vk, held), want, "vk {vk:#x} {held:?}");
        }
    }

    #[test]
    fn per_app_rows() {
        let groups = Groups::default();
        let explorer = |vk| cmd_target(vk, PLAIN, App::Explorer, &groups);
        assert_eq!(explorer(keys::UP), chord_to(Mods::ALT, keys::UP));
        assert_eq!(explorer(keys::DOWN), chord_to(Mods::NONE, keys::RETURN));
        assert_eq!(explorer(keys::BACK), chord_to(Mods::NONE, keys::DELETE));
        assert_eq!(explorer(letter('I')), chord_to(Mods::ALT, keys::RETURN));
        assert_eq!(explorer(letter('C')), chord_to(Mods::CTRL, letter('C')));
        let terminal = |vk| cmd_target(vk, PLAIN, App::Terminal, &groups);
        assert_eq!(
            terminal(letter('C')),
            chord_to(Mods::CTRL | Mods::SHIFT, letter('C'))
        );
        assert_eq!(
            terminal(letter('V')),
            chord_to(Mods::CTRL | Mods::SHIFT, letter('V'))
        );
        assert_eq!(terminal(letter('X')), chord_to(Mods::CTRL, letter('X')));
    }

    #[test]
    fn groups_switch_rows_off() {
        let off = Groups {
            apps_windows: false,
            text_navigation: false,
            ..Groups::default()
        };
        let cmd_off = |vk| cmd_target(vk, PLAIN, App::Other, &off);
        assert_eq!(cmd_off(letter('Q')), chord_to(Mods::CTRL, letter('Q')));
        assert_eq!(cmd_off(keys::LEFT), chord_to(Mods::CTRL, keys::LEFT));
        let none = Groups {
            cmd_as_ctrl: false,
            win_key_chord: false,
            ..off
        };
        assert_eq!(
            cmd_target(letter('C'), PLAIN, App::Other, &none),
            Target::Nothing
        );
        assert_eq!(
            cmd_target(letter('R'), CTRL, App::Other, &none),
            Target::Nothing
        );
        let no_finder = Groups {
            finder_keys: false,
            ..Groups::default()
        };
        assert_eq!(
            cmd_target(keys::UP, PLAIN, App::Explorer, &no_finder),
            chord_to(Mods::CTRL, keys::HOME)
        );
    }

    #[test]
    fn option_rows() {
        let groups = Groups::default();
        let opt = |vk, shift| option_target(vk, shift, &groups);
        assert_eq!(opt(keys::LEFT, false), chord_to(Mods::CTRL, keys::LEFT));
        assert_eq!(opt(keys::BACK, false), chord_to(Mods::CTRL, keys::BACK));
        assert_eq!(opt(keys::DELETE, false), chord_to(Mods::CTRL, keys::DELETE));
        assert_eq!(
            opt(keys::UP, true),
            chord_to(Mods::CTRL | Mods::SHIFT, keys::UP)
        );
        assert_eq!(
            opt(keys::RIGHT, true),
            chord_to(Mods::CTRL | Mods::SHIFT, keys::RIGHT)
        );
        assert_eq!(opt(keys::UP, false), Target::AsIs);
        assert_eq!(opt(keys::TAB, false), Target::AsIs);
        assert_eq!(opt(keys::F4, false), Target::AsIs);
        assert_eq!(opt(letter('E'), false), chord_to(Mods::ALTGR, letter('E')));
        assert_eq!(
            opt(letter('E'), true),
            chord_to(Mods::ALTGR | Mods::SHIFT, letter('E'))
        );
        assert_eq!(opt(keys::SPACE, false), chord_to(Mods::ALTGR, keys::SPACE));
        let plain = Groups {
            typography: false,
            text_navigation: false,
            ..groups
        };
        assert_eq!(option_target(letter('E'), false, &plain), Target::AsIs);
        assert_eq!(option_target(keys::LEFT, false, &plain), Target::AsIs);
    }
}
