//! The key engine: turns physical key events into what Windows should see.

use crate::config::Groups;
use crate::keys;
use crate::launcher::SEARCH;
use crate::mods::{ModKeys, Mods};
use crate::rules::{self, App, Chord, Command, Held, Target};
use std::collections::HashMap;

/// The value rekey puts in `dwExtraInfo` of every event it sends, so the hook skips it.
pub const MARKER: usize = 0x5245_4B59;

/// Who an event came from, as far as the low-level hook can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Rekey sent it.
    Rekey,
    /// The user typed it, or a program Rekey remaps like typing.
    Typed,
    /// Another program sent it through `SendInput`.
    OtherProgram,
}

/// How the hook sorts events by [`Source`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sources {
    /// Treat other programs' events as typed, from `[input] remap_other_programs`.
    pub remap_other_programs: bool,
    /// A `dwExtraInfo` value whose injected events count as typed. Only the live check sets
    /// it, so it can type through `SendInput`.
    pub typed_tag: Option<usize>,
}

impl Sources {
    /// The source of an event with Windows' injected flag `injected` and `dwExtraInfo`
    /// `extra`. A virtual keyboard that types through a driver, as Logitech G Hub's does,
    /// carries no injected flag and counts as typed.
    pub fn of(self, injected: bool, extra: usize) -> Source {
        if extra == MARKER {
            Source::Rekey
        } else if injected && !self.remap_other_programs && self.typed_tag != Some(extra) {
            Source::OtherProgram
        } else {
            Source::Typed
        }
    }
}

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
    /// An excluded app, such as a game, is in focus: Cmd and Option reach Windows as the
    /// Windows key and Alt, and `CapsLock` still switches the language.
    Excluded,
    /// The user paused rekey.
    Off,
    /// An elevated window is in focus. Windows calls the hook for none of the keys typed there
    /// and drops the keys Rekey sends there, so this mode sees only keys caught in the focus
    /// change. Cmd does nothing and every other key passes through unchanged. When focus
    /// leaves, [`Engine::resync`] catches up.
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
    /// Cmd keys pressed in elevated mode, which Windows never sees.
    dead_cmd: ModKeys,
    /// Modifiers another program released while Windows held them for Rekey or the user. A
    /// program that presses one back, as `AutoHotkey`'s `Send` does, gives Windows its key again.
    taken: ModKeys,
    /// Modifiers another program pressed that Windows still holds.
    foreign: ModKeys,
    /// Modifiers Rekey let go of as focus moved into an elevated window, or in a reset while
    /// one had focus. Windows may have dropped those releases, so it may still hold them for
    /// Rekey.
    dropped: ModKeys,
    /// Mapped keys a reset let go of while an elevated window had focus. Windows may still
    /// hold them.
    dropped_keys: Vec<u16>,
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
    /// Nothing but Ctrl went down, and no button, since the Cmd layer began.
    cmd_alone: bool,
    /// Ctrl was held at some point since the Cmd layer began.
    ctrl_joined: bool,
    cmd_space: Chord,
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
            taken: ModKeys::NONE,
            foreign: ModKeys::NONE,
            dropped: ModKeys::NONE,
            dropped_keys: Vec::new(),
            touched: true,
            pressed: HashMap::new(),
            caps_held: false,
            mouse_hook: false,
            pending_f11: false,
            option_passed: false,
            cmd_alone: false,
            ctrl_joined: false,
            cmd_space: SEARCH,
        }
    }

    pub fn set_groups(&mut self, groups: Groups) {
        self.groups = groups;
    }

    pub fn set_lang_hotkey(&mut self, lang: LangHotkey) {
        self.lang = lang;
    }

    /// Sets what Cmd+Space sends, from the `[launcher]` setting.
    pub fn set_cmd_space(&mut self, chord: Chord) {
        self.cmd_space = chord;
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
        if down && self.cmd_held() {
            match ModKeys::from_vk(vk) {
                Some(key) if key.intersects(ModKeys::WIN) => {}
                Some(key) if key.intersects(ModKeys::CTRL) => self.ctrl_joined = true,
                _ => self.cmd_alone = false,
            }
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
        self.forget_taken(vk, down);
        if !down && decision == Decision::Pass {
            // Windows keeps one state per key, so the user's release let go of a program's too.
            if let Some(key) = ModKeys::from_vk(vk) {
                self.foreign.remove(key);
            }
        }
        if adopted.is_empty() {
            return decision;
        }
        match decision {
            Decision::Pass => adopted.push(key(vk, down)),
            Decision::Swallow(out) => adopted.extend(out),
        }
        Decision::Swallow(adopted)
    }

    /// Turns Windows keys held since an excluded app, a pause, or an elevated window into Cmd, so that
    /// Cmd+L in the app now in focus doesn't lock the PC.
    fn adopt_held_cmd(&mut self, vk: u16, down: bool, out: &mut Vec<Output>) {
        let raw = std::mem::replace(&mut self.raw_win, ModKeys::NONE);
        let dead = std::mem::replace(&mut self.dead_cmd, ModKeys::NONE);
        let in_windows = collect(raw.iter().filter(|k| self.os.contains(*k)));
        self.apply(in_windows, ModKeys::NONE, out);
        self.cmd_alone = false;
        let starting = !self.cmd_held();
        self.phys.insert(raw | dead);
        let ending = !down
            && ModKeys::from_vk(vk)
                .is_some_and(|k| k.intersects(ModKeys::WIN) && self.phys.without(k).is_empty());
        if starting && !ending && self.watches_clicks() {
            self.mouse_hook = true;
            out.push(Output::Command(Command::MouseHook(true)));
        }
    }

    /// Whether the mouse hook runs while Cmd is held: for Cmd+click, and so a click keeps a
    /// Ctrl+Cmd hold from counting as a tap.
    fn watches_clicks(&self) -> bool {
        self.groups.cmd_as_ctrl || self.groups.win_key_chord
    }

    /// Notes a key another program sent, which passes through unchanged. The engine never
    /// counts it as held, so a Windows key from another program never becomes Cmd. When the
    /// program releases a modifier Windows held for Rekey or the user, Windows lets go of it,
    /// so the next shortcut presses it again. When the program presses that modifier back,
    /// Windows holds it again, and the user's release lets go of it.
    pub fn on_other_program_key(&mut self, event: KeyEvent) {
        if let Some(key) = ModKeys::from_vk(event.vk) {
            if event.down {
                self.foreign.insert(key);
            } else {
                self.foreign.remove(key);
            }
            if !event.down && self.os.contains(key) {
                self.os.remove(key);
                self.taken.insert(key);
            } else if event.down && self.taken.contains(key) {
                self.taken.remove(key);
                self.os.insert(key);
                if ModKeys::MENU.contains(key) {
                    self.touched = false;
                }
            }
        } else if event.down {
            // A key reached Windows, so releasing Alt or Win won't open a menu.
            self.touched = true;
        } else if self.pressed.get(&event.vk) == Some(&Pressed::Passed) {
            // Windows let go of the key, so the user's release has nothing left to undo.
            self.pressed.remove(&event.vk);
        }
        if event.down {
            self.on_other_input();
        }
    }

    /// Forgets a modifier another program took once neither the user nor a held Cmd wants it,
    /// so a program that later holds that key keeps it to itself.
    fn forget_taken(&mut self, vk: u16, down: bool) {
        if let Some(key) = ModKeys::from_vk(vk).filter(|_| !down) {
            self.taken.remove(key);
        }
        if !self.cmd_held() {
            self.taken = collect(
                self.taken
                    .iter()
                    .filter(|k| (self.phys | self.raw_win).contains(*k)),
            );
        }
    }

    /// Notes input the engine doesn't remap: a wheel turn, an X button, or another program's
    /// click or key. Any of it keeps a Ctrl+Cmd hold from counting as a tap that opens Start.
    pub fn on_other_input(&mut self) {
        if self.cmd_held() {
            self.cmd_alone = false;
        }
    }

    pub fn on_mouse_button(&mut self, button: MouseButton, down: bool) -> Decision {
        if down && self.cmd_held() {
            self.cmd_alone = false;
        }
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

    /// Returns Windows' modifiers to what's physically held as focus moves from an ordinary
    /// window into an elevated one, where Windows may drop these releases.
    pub fn enter_elevated(&mut self) -> Vec<Output> {
        let before = self.os;
        let out = self.release_injected();
        self.dropped = before.without(self.os);
        out
    }

    /// Rebuilds the held-key state after a stretch the hook didn't see. Windows doesn't call
    /// a low-level hook for keys typed into a window of a higher integrity level, and it
    /// silently drops keys Rekey sends there, releases included.
    ///
    /// `physical` is the modifiers the keyboard holds, from raw input, and `caps` whether it
    /// holds Caps Lock. `held` says whether Windows sees a key down. The result releases what
    /// Rekey left down in Windows and never presses a key.
    pub fn resync(
        &mut self,
        physical: ModKeys,
        caps: bool,
        held: impl Fn(u16) -> bool,
    ) -> Vec<Output> {
        let mut windows = collect(ModKeys::ANY.iter().filter(|k| held(k.vk())));
        // On an AltGr layout, Windows wraps AltGr in a left Ctrl of its own. Raw input reports
        // only what the keyboard sends, so that Ctrl is AltGr's, and its release comes with
        // AltGr's. When Rekey pressed a left Ctrl itself, Windows may still hold that one
        // instead, as on a layout where right Alt is plain Alt, so Rekey lets go of it.
        let rekeys = self.os.without(self.phys) | self.dropped;
        if windows.contains(ModKeys::RALT | ModKeys::LCTRL)
            && physical.contains(ModKeys::RALT)
            && !physical.contains(ModKeys::LCTRL)
            && !rekeys.contains(ModKeys::LCTRL)
        {
            windows.remove(ModKeys::LCTRL);
        }
        self.dropped = ModKeys::NONE;
        // Raw input outlives a reset, so a key counts as held only when Windows or the engine
        // saw it go down too.
        let known = self.phys | self.raw_win | self.dead_cmd;
        let physical = collect(
            physical
                .iter()
                .filter(|k| windows.contains(*k) || known.contains(*k)),
        );
        // A Cmd key pressed during the gap reached Windows as the Windows key, which the next
        // key in an ordinary window adopts as Cmd.
        let raw_win = collect(
            physical
                .iter()
                .filter(|k| ModKeys::WIN.contains(*k) && windows.contains(*k)),
        );
        self.phys = physical.without(raw_win);
        self.raw_win = raw_win;
        self.dead_cmd = ModKeys::NONE;
        self.taken = ModKeys::NONE;
        self.foreign = collect(self.foreign.iter().filter(|k| windows.contains(*k)));
        self.os = windows;
        self.option_passed = windows.contains(ModKeys::LALT);
        // A Caps Lock Windows sees down went down again in the elevated window, as itself.
        self.caps_held &= caps && !held(keys::CAPITAL);
        let mut out = Vec::new();
        let mut released = Vec::new();
        for (vk, pressed) in std::mem::take(&mut self.pressed) {
            match pressed {
                Pressed::Passed if held(vk) => {
                    self.pressed.insert(vk, Pressed::Passed);
                }
                Pressed::Mapped(target) if held(target) => {
                    out.push(key(target, false));
                    released.push(target);
                }
                _ => {}
            }
        }
        for target in std::mem::take(&mut self.dropped_keys) {
            if held(target) && !released.contains(&target) {
                out.push(key(target, false));
                released.push(target);
            }
        }
        // A key pressed in the elevated window and still down reached Windows as itself, so
        // a repeat that now means something else lets go of it first.
        for vk in 0x08..=0xFE {
            let tracked = ModKeys::from_vk(vk).is_some()
                || matches!(vk, keys::SHIFT | keys::CONTROL | keys::MENU | keys::DUMMY)
                || (vk == keys::CAPITAL && self.caps_held)
                || released.contains(&vk)
                || self.pressed.contains_key(&vk);
            if !tracked && held(vk) {
                self.pressed.insert(vk, Pressed::Passed);
            }
        }
        if !self.cmd_held() {
            self.pending_f11 = false;
            // A dummy key goes ahead of a released Alt or Windows key, so it opens no menu.
            self.touched = false;
            let stale = collect(self.os.iter().filter(|k| !self.natural().contains(*k)));
            self.apply(stale, ModKeys::NONE, &mut out);
        }
        self.touched = true;
        self.cmd_alone = false;
        let hook = self.cmd_held() && self.watches_clicks();
        if hook != self.mouse_hook {
            self.mouse_hook = hook;
            out.push(Output::Command(Command::MouseHook(hook)));
        }
        out
    }

    /// Releases everything rekey sent and forgets every held key. In `Mode::Elevated` Windows
    /// may drop these releases, so the next [`Engine::resync`] still counts the modifiers as
    /// possibly Rekey's.
    pub fn reset(&mut self, mode: Mode) -> Vec<Output> {
        let mut out = Vec::new();
        let mut released = Vec::new();
        for target in self.pressed.values() {
            if let Pressed::Mapped(vk) = *target {
                out.push(key(vk, false));
                released.push(vk);
            }
        }
        let (dropped, dropped_keys) = if mode == Mode::Elevated {
            released.extend(std::mem::take(&mut self.dropped_keys));
            (self.dropped | self.os, released)
        } else {
            (ModKeys::NONE, Vec::new())
        };
        self.apply(self.os, ModKeys::NONE, &mut out);
        if self.mouse_hook {
            out.push(Output::Command(Command::MouseHook(false)));
        }
        let cmd_space = self.cmd_space;
        *self = Self::new(self.groups, self.lang);
        self.cmd_space = cmd_space;
        self.dropped = dropped;
        self.dropped_keys = dropped_keys;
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
            if !self.cmd_held() {
                self.cmd_alone = self.phys.without(ModKeys::CTRL).is_empty()
                    && self.pressed.is_empty()
                    && !self.caps_held;
                self.ctrl_joined = self.phys.intersects(ModKeys::CTRL);
                if self.watches_clicks() {
                    self.mouse_hook = true;
                    out.push(Output::Command(Command::MouseHook(true)));
                }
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
            // A key the engine never saw go down. Windows lets go of Rekey's key too.
            self.os.remove(cmd);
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
            let ctrl_cmd_tap = std::mem::take(&mut self.cmd_alone)
                && self.ctrl_joined
                && self.groups.win_key_chord
                && mode == Mode::Active;
            if ctrl_cmd_tap {
                // A Windows key tap with nothing else held opens Start. It goes out without
                // the dummy key that keeps other Windows key releases from doing that.
                self.transition(Mods::WIN, &mut out);
                out.push(key(keys::LWIN, false));
                self.os.remove(ModKeys::LWIN);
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
            return Decision::Pass;
        }
        // Rekey released the key for a target, or another program did. A key of the same kind
        // that Rekey pressed in its place goes with it, unless a held Cmd still needs it.
        let mut out = Vec::new();
        if !self.cmd_held() {
            let kind = Mods::KINDS
                .iter()
                .find(|(_, kind_keys, _)| kind_keys.contains(mod_key))
                .map_or(ModKeys::NONE, |(_, kind_keys, _)| *kind_keys);
            let natural = self.natural();
            let stale = collect(
                self.os
                    .iter()
                    .filter(|k| kind.contains(*k) && !natural.contains(*k)),
            );
            self.apply(stale, ModKeys::NONE, &mut out);
        }
        Decision::Swallow(out)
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
        // With another modifier down, Windows wouldn't match the hot key. A program's modifier
        // would also come up with the hot key's own release.
        let out = if self.phys.intersects(ModKeys::CTRL) {
            vec![key(keys::CAPITAL, true), key(keys::CAPITAL, false)]
        } else if !(self.os | self.foreign).is_empty() {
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
                self.cmd_space,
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
                // A Ctrl or Shift the user holds goes back down itself. Pressing the left one
                // instead could later let go of a left one the user holds but Rekey lost
                // track of in an elevated window.
                let held = self.phys.iter().find(|k| {
                    kind_keys.contains(*k) && (ModKeys::CTRL | ModKeys::SHIFT).contains(*k)
                });
                press.insert(held.unwrap_or(press_key));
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
            self.foreign.remove(mod_key);
        }
        for mod_key in press.iter() {
            out.push(key(mod_key.vk(), true));
            self.os.insert(mod_key);
            self.taken.remove(mod_key);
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
