//! The key engine: turns physical key events into what Windows should see.

use crate::config::Groups;
use crate::keys;
use crate::mods::{ModKeys, Mods};
use crate::rules::{self, App, Command, Held, Target};
use std::collections::HashMap;

/// The value rekey puts in `dwExtraInfo` of every event it sends, so the hook skips it.
pub const MARKER: usize = 0x5245_4B59;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub vk: u16,
    pub scan: u16,
    pub down: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Active,
    /// A game is in focus: Cmd and Option reach Windows as the Windows key and Alt, and
    /// `CapsLock` still switches the language.
    Game,
    /// The user paused rekey.
    Off,
    /// An elevated window is in focus, where Windows blocks the keys rekey sends. Cmd does
    /// nothing and every other key passes through unchanged.
    Elevated,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub mode: Mode,
    pub app: App,
}

/// The hot key set in Windows' "Input language hot keys".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LangHotkey {
    CtrlShift,
    AltShift,
    #[default]
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Key { vk: u16, down: bool },
    Mouse { button: MouseButton, down: bool },
    Command(Command),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Pass,
    /// Block the event and send these outputs in its place.
    Swallow(Vec<Output>),
}

/// What became of a non-modifier key's last press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pressed {
    Passed,
    Swallowed,
    /// rekey sent this key down in its place.
    Mapped(u16),
}

#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct Engine {
    groups: Groups,
    lang: LangHotkey,
    /// Modifiers physically held. Cmd keys are here only while they form a Cmd layer.
    phys: ModKeys,
    /// Modifiers Windows believes are held.
    os: ModKeys,
    /// Windows keys passed through as themselves because Cmd went down while paused.
    raw_win: ModKeys,
    /// Cmd keys pressed in an elevated window, which Windows never sees.
    dead_cmd: ModKeys,
    /// A non-modifier key reached Windows since Alt, `AltGr`, or Win last went down there,
    /// so releasing them won't count as a lone tap.
    touched: bool,
    pressed: HashMap<u16, Pressed>,
    caps_held: bool,
    mouse_hook: bool,
    /// A bare F11 waiting for Cmd to come up.
    pending_f11: bool,
    /// Windows saw the physical left Option go down, rather than holding an Alt of rekey's.
    option_passed: bool,
}

impl Engine {
    pub fn new(groups: Groups, lang: LangHotkey) -> Self {
        Self {
            groups,
            lang,
            phys: ModKeys::NONE,
            os: ModKeys::NONE,
            raw_win: ModKeys::NONE,
            dead_cmd: ModKeys::NONE,
            touched: true,
            pressed: HashMap::new(),
            caps_held: false,
            mouse_hook: false,
            pending_f11: false,
            option_passed: false,
        }
    }

    pub fn set_groups(&mut self, groups: Groups) {
        self.groups = groups;
    }

    pub fn set_lang_hotkey(&mut self, lang: LangHotkey) {
        self.lang = lang;
    }

    /// Whether a Cmd key is held as Cmd rather than passed through as the Windows key.
    pub fn cmd_held(&self) -> bool {
        self.phys.intersects(ModKeys::WIN)
    }

    pub fn on_key(&mut self, event: KeyEvent, ctx: &Context) -> Decision {
        let KeyEvent { vk, scan, down } = event;
        if vk == keys::LCONTROL && scan == keys::ALTGR_FAKE_CTRL_SCAN {
            // Windows applies the fake Ctrl to its own left Ctrl, so letting its release through
            // would drop a left Ctrl that's held or injected.
            return if !down && self.os.contains(ModKeys::LCTRL) {
                Decision::Swallow(Vec::new())
            } else {
                Decision::Pass
            };
        }
        if matches!(vk, keys::SHIFT | keys::CONTROL | keys::MENU) {
            return Decision::Pass;
        }
        let mut adopted = Vec::new();
        if ctx.mode == Mode::Active && !(self.raw_win | self.dead_cmd).is_empty() {
            self.adopt_held_cmd(vk, down, &mut adopted);
        }
        let decision = match ModKeys::from_vk(vk) {
            Some(key) if key.intersects(ModKeys::WIN) => self.on_cmd(key, down, ctx.mode),
            Some(ModKeys::LALT) => self.on_option(down, ctx.mode),
            Some(key) => self.on_ctrl_shift(key, down),
            None if vk == keys::CAPITAL => self.on_caps(down, *ctx),
            None if down => self.on_other_down(vk, *ctx),
            None => self.on_other_up(vk),
        };
        if adopted.is_empty() {
            return decision;
        }
        match decision {
            Decision::Pass => adopted.push(key(vk, down)),
            Decision::Swallow(out) => adopted.extend(out),
        }
        Decision::Swallow(adopted)
    }

    /// Turns Windows keys held since a game, a pause, or an elevated window into Cmd, so that
    /// Cmd+L in the app now in focus doesn't lock the PC.
    fn adopt_held_cmd(&mut self, vk: u16, down: bool, out: &mut Vec<Output>) {
        let raw = std::mem::replace(&mut self.raw_win, ModKeys::NONE);
        let dead = std::mem::replace(&mut self.dead_cmd, ModKeys::NONE);
        let in_windows = collect(raw.iter().filter(|k| self.os.contains(*k)));
        self.apply(in_windows, ModKeys::NONE, out);
        let starting = !self.cmd_held();
        self.phys.insert(raw | dead);
        let ending = !down
            && ModKeys::from_vk(vk)
                .is_some_and(|k| k.intersects(ModKeys::WIN) && self.phys.without(k).is_empty());
        if starting && !ending && self.groups.cmd_as_ctrl {
            self.mouse_hook = true;
            out.push(Output::Command(Command::MouseHook(true)));
        }
    }

    pub fn on_mouse_button(&mut self, button: MouseButton, down: bool) -> Decision {
        if !down || !self.cmd_held() || !self.groups.cmd_as_ctrl {
            return Decision::Pass;
        }
        let mut out = Vec::new();
        self.transition(self.natural().kinds() | Mods::CTRL, &mut out);
        if out.is_empty() {
            return Decision::Pass;
        }
        out.push(Output::Mouse { button, down });
        Decision::Swallow(out)
    }

    /// Returns Windows' modifiers to what's physically held.
    pub fn release_injected(&mut self) -> Vec<Output> {
        let mut out = Vec::new();
        self.restore(&mut out);
        out
    }

    /// Releases everything rekey sent and forgets every held key.
    pub fn reset(&mut self) -> Vec<Output> {
        let mut out = Vec::new();
        for target in self.pressed.values() {
            if let Pressed::Mapped(vk) = *target {
                out.push(key(vk, false));
            }
        }
        self.apply(self.os, ModKeys::NONE, &mut out);
        if self.mouse_hook {
            out.push(Output::Command(Command::MouseHook(false)));
        }
        *self = Self::new(self.groups, self.lang);
        out
    }

    fn on_cmd(&mut self, cmd: ModKeys, down: bool, mode: Mode) -> Decision {
        if down {
            if self.raw_win.contains(cmd) {
                return if self.os.contains(cmd) {
                    Decision::Pass
                } else {
                    Decision::Swallow(Vec::new())
                };
            }
            if self.phys.contains(cmd) || self.dead_cmd.contains(cmd) {
                return Decision::Swallow(Vec::new());
            }
            if mode == Mode::Elevated && !self.cmd_held() {
                self.dead_cmd.insert(cmd);
                return Decision::Swallow(Vec::new());
            }
            if mode != Mode::Active && !self.cmd_held() {
                self.raw_win.insert(cmd);
                self.os.insert(cmd);
                self.touched = false;
                return Decision::Pass;
            }
            let mut out = Vec::new();
            if !self.cmd_held() && self.groups.cmd_as_ctrl {
                self.mouse_hook = true;
                out.push(Output::Command(Command::MouseHook(true)));
            }
            self.phys.insert(cmd);
            return Decision::Swallow(out);
        }
        if self.dead_cmd.contains(cmd) {
            self.dead_cmd.remove(cmd);
            return Decision::Swallow(Vec::new());
        }
        if self.raw_win.contains(cmd) {
            self.raw_win.remove(cmd);
            if !self.os.contains(cmd) {
                return Decision::Swallow(Vec::new());
            }
            self.os.remove(cmd);
            return Decision::Pass;
        }
        if !self.phys.contains(cmd) {
            return Decision::Pass;
        }
        self.phys.remove(cmd);
        let mut out = Vec::new();
        if !self.cmd_held() {
            if std::mem::take(&mut self.pending_f11) {
                self.transition(Mods::NONE, &mut out);
                out.extend([key(keys::F11, true), key(keys::F11, false)]);
                self.touched = true;
            }
            // An Alt that is rekey's goes with Cmd, so Cmd+Tab commits even with Option held.
            let rekeys_alt = self.phys.contains(ModKeys::LALT) && !self.option_passed;
            let want = self.natural();
            self.restore_to(
                if rekeys_alt {
                    want.without(ModKeys::LALT)
                } else {
                    want
                },
                &mut out,
            );
            if self.mouse_hook {
                self.mouse_hook = false;
                out.push(Output::Command(Command::MouseHook(false)));
            }
        }
        Decision::Swallow(out)
    }

    fn on_option(&mut self, down: bool, mode: Mode) -> Decision {
        let alt = ModKeys::LALT;
        if down {
            let repeat = self.phys.contains(alt);
            self.phys.insert(alt);
            if repeat {
                return Decision::Swallow(Vec::new());
            }
            self.option_passed = !self.os.contains(alt);
            if !self.option_passed {
                return Decision::Swallow(Vec::new());
            }
            self.os.insert(alt);
            self.touched = false;
            return Decision::Pass;
        }
        if !self.phys.contains(alt) {
            self.os.remove(alt);
            return Decision::Pass;
        }
        self.phys.remove(alt);
        if self.cmd_held() {
            return Decision::Swallow(Vec::new());
        }
        let only_alt_differs = self.os.contains(alt) && self.os.without(alt) == self.natural();
        if only_alt_differs && (self.touched || mode != Mode::Active) {
            self.os.remove(alt);
            return Decision::Pass;
        }
        let mut out = Vec::new();
        self.restore(&mut out);
        Decision::Swallow(out)
    }

    fn on_ctrl_shift(&mut self, mod_key: ModKeys, down: bool) -> Decision {
        if down {
            // A repeat while Windows doesn't see the key means rekey released it for a target.
            let repeat = self.phys.contains(mod_key);
            self.phys.insert(mod_key);
            if repeat || self.os.contains(mod_key) {
                return Decision::Swallow(Vec::new());
            }
            self.os.insert(mod_key);
            if ModKeys::MENU.contains(mod_key) {
                self.touched = false;
            }
            return Decision::Pass;
        }
        // A key the engine never saw go down was down before rekey started, so Windows has it.
        let seen = self.phys.contains(mod_key);
        self.phys.remove(mod_key);
        if self.os.contains(mod_key) || !seen {
            self.os.remove(mod_key);
            Decision::Pass
        } else {
            Decision::Swallow(Vec::new())
        }
    }

    fn on_caps(&mut self, down: bool, ctx: Context) -> Decision {
        if self.caps_held {
            self.caps_held = down;
            return Decision::Swallow(Vec::new());
        }
        // A hold that began as an ordinary key stays one until it comes up.
        let switching = self.groups.language_switch
            && !matches!(ctx.mode, Mode::Off | Mode::Elevated)
            && !self.pressed.contains_key(&keys::CAPITAL);
        if !down {
            return self.on_other_up(keys::CAPITAL);
        }
        if !switching {
            return self.on_other_down(keys::CAPITAL, ctx);
        }
        self.caps_held = true;
        let out = if self.phys.intersects(ModKeys::CTRL) {
            vec![key(keys::CAPITAL, true), key(keys::CAPITAL, false)]
        } else if !self.os.is_empty() {
            vec![Output::Command(Command::SwitchLanguage)]
        } else {
            match self.lang {
                LangHotkey::CtrlShift => vec![
                    key(keys::LCONTROL, true),
                    key(keys::LSHIFT, true),
                    key(keys::LSHIFT, false),
                    key(keys::LCONTROL, false),
                ],
                LangHotkey::AltShift => vec![
                    key(keys::LMENU, true),
                    key(keys::LSHIFT, true),
                    key(keys::LSHIFT, false),
                    key(keys::DUMMY, true),
                    key(keys::DUMMY, false),
                    key(keys::LMENU, false),
                ],
                LangHotkey::None => vec![Output::Command(Command::SwitchLanguage)],
            }
        };
        Decision::Swallow(out)
    }

    fn on_other_down(&mut self, vk: u16, ctx: Context) -> Decision {
        let previous = self.pressed.get(&vk).copied();
        let mut out = Vec::new();
        let now = self.press(vk, ctx, previous.is_some(), &mut out);
        // A held key whose meaning changed, as when Cmd comes up during auto-repeat, lets go
        // of what Windows saw it as before.
        let seen = |pressed| match pressed {
            Pressed::Passed => Some(vk),
            Pressed::Mapped(target) => Some(target),
            Pressed::Swallowed => None,
        };
        let stale = previous
            .and_then(seen)
            .filter(|held| seen(now) != Some(*held));
        self.pressed.insert(vk, now);
        match stale {
            None if now == Pressed::Passed => Decision::Pass,
            None => Decision::Swallow(out),
            Some(stale) => {
                out.insert(0, key(stale, false));
                if now == Pressed::Passed {
                    out.push(key(vk, true));
                }
                Decision::Swallow(out)
            }
        }
    }

    fn press(&mut self, vk: u16, ctx: Context, repeat: bool, out: &mut Vec<Output>) -> Pressed {
        let option = self.phys.contains(ModKeys::LALT);
        let ctrl = self.phys.intersects(ModKeys::CTRL);
        let shift = self.phys.intersects(ModKeys::SHIFT);
        let target = if self.cmd_held() {
            rules::cmd_target(
                vk,
                Held {
                    ctrl,
                    shift,
                    option,
                },
                ctx.app,
                &self.groups,
            )
        } else if !self.dead_cmd.is_empty()
            || (ctx.mode == Mode::Elevated && !self.raw_win.is_empty())
        {
            return Pressed::Swallowed;
        } else if ctx.mode != Mode::Active {
            self.touched = true;
            return Pressed::Passed;
        } else if option && !ctrl {
            rules::option_target(vk, shift, &self.groups)
        } else {
            Target::AsIs
        };
        match target {
            Target::Nothing => Pressed::Swallowed,
            Target::AsIs => self.send(vk, self.natural().kinds(), vk, out),
            // Windows 11's full screen experience watches for Win+F11 below the low-level hooks,
            // so it sees the physical Cmd with a bare F11 and takes over the screen.
            Target::Chord(chord) if chord.vk == keys::F11 && chord.mods == Mods::NONE => {
                self.pending_f11 = true;
                Pressed::Swallowed
            }
            Target::Chord(chord) => self.send(vk, chord.mods, chord.vk, out),
            Target::Sequence(chords) => {
                for chord in chords {
                    self.transition(chord.mods, out);
                    out.extend([key(chord.vk, true), key(chord.vk, false)]);
                }
                self.touched = true;
                Pressed::Swallowed
            }
            Target::Command(command) => {
                if !repeat {
                    out.push(Output::Command(command));
                }
                Pressed::Swallowed
            }
        }
    }

    /// Holds `target` down with `mods`, passing the physical `vk` when that's the same thing.
    fn send(&mut self, vk: u16, mods: Mods, target: u16, out: &mut Vec<Output>) -> Pressed {
        self.transition(mods, out);
        self.touched = true;
        if out.is_empty() && target == vk {
            return Pressed::Passed;
        }
        out.push(key(target, true));
        Pressed::Mapped(target)
    }

    fn on_other_up(&mut self, vk: u16) -> Decision {
        match self.pressed.remove(&vk) {
            Some(Pressed::Mapped(target)) => Decision::Swallow(vec![key(target, false)]),
            Some(Pressed::Swallowed) => Decision::Swallow(Vec::new()),
            Some(Pressed::Passed) | None => Decision::Pass,
        }
    }

    /// The modifiers Windows should see when no target needs others. A raw Windows key that a
    /// target released stays released.
    fn natural(&self) -> ModKeys {
        let raw = collect(self.raw_win.iter().filter(|k| self.os.contains(*k)));
        self.phys.without(ModKeys::WIN) | raw
    }

    fn restore(&mut self, out: &mut Vec<Output>) {
        self.restore_to(self.natural(), out);
    }

    fn restore_to(&mut self, want: ModKeys, out: &mut Vec<Output>) {
        let release = self.os.iter().filter(|k| !want.contains(*k));
        let press = want.iter().filter(|k| !self.os.contains(*k));
        let (release, press) = (collect(release), collect(press));
        self.apply(release, press, out);
    }

    /// Moves Windows' modifiers to exactly the kinds in `want`, keeping keys already held.
    fn transition(&mut self, want: Mods, out: &mut Vec<Output>) {
        let mut release = ModKeys::NONE;
        let mut press = ModKeys::NONE;
        for (kind, kind_keys, press_key) in Mods::KINDS {
            if !want.contains(kind) {
                release.insert(collect(self.os.iter().filter(|k| kind_keys.contains(*k))));
            } else if !self.os.intersects(kind_keys) {
                press.insert(press_key);
            }
        }
        self.apply(release, press, out);
    }

    fn apply(&mut self, release: ModKeys, press: ModKeys, out: &mut Vec<Output>) {
        for mod_key in release.iter() {
            if ModKeys::MENU.contains(mod_key) && !self.touched {
                out.extend([key(keys::DUMMY, true), key(keys::DUMMY, false)]);
                self.touched = true;
            }
            out.push(key(mod_key.vk(), false));
            self.os.remove(mod_key);
        }
        for mod_key in press.iter() {
            out.push(key(mod_key.vk(), true));
            self.os.insert(mod_key);
            if ModKeys::MENU.contains(mod_key) {
                self.touched = false;
            }
        }
    }
}

fn key(vk: u16, down: bool) -> Output {
    Output::Key { vk, down }
}

fn collect(set: impl Iterator<Item = ModKeys>) -> ModKeys {
    set.fold(ModKeys::NONE, |all, one| all | one)
}
