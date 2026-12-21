//! Scenario tests for the key engine. A simulator feeds physical events, applies each decision
//! to a model of the keys Windows believes are down, and checks for lone Alt or Win taps.

use proptest::prelude::*;
use rekey_core::keys::{self, letter};
use rekey_core::{
    App, Command, Config, Context, Decision, Engine, Groups, KeyEvent, LangHotkey, ModKeys, Mode,
    MouseButton, Output, Source, Sources,
};
use std::collections::BTreeSet;

const C: u16 = letter('C');
const E: u16 = letter('E');
const F: u16 = letter('F');
const I: u16 = letter('I');
const K: u16 = letter('K');
const Q: u16 = letter('Q');
const R: u16 = letter('R');
const T: u16 = letter('T');
const V: u16 = letter('V');
const HOOK_ON: Output = Output::Command(Command::MouseHook(true));
const HOOK_OFF: Output = Output::Command(Command::MouseHook(false));
const MENU_KEYS: [u16; 4] = [keys::LMENU, keys::RMENU, keys::LWIN, keys::RWIN];

fn kd(vk: u16) -> Output {
    Output::Key { vk, down: true }
}

fn ku(vk: u16) -> Output {
    Output::Key { vk, down: false }
}

fn swallow<const N: usize>(outputs: [Output; N]) -> Decision {
    Decision::Swallow(outputs.to_vec())
}

const DUMMY_TAP: [Output; 2] = [
    Output::Key {
        vk: keys::DUMMY,
        down: true,
    },
    Output::Key {
        vk: keys::DUMMY,
        down: false,
    },
];

fn with_dummy<const N: usize>(rest: [Output; N]) -> Decision {
    Decision::Swallow(DUMMY_TAP.iter().chain(rest.iter()).copied().collect())
}

struct Sim {
    engine: Engine,
    ctx: Context,
    physical: BTreeSet<u16>,
    windows: BTreeSet<u16>,
    mouse: BTreeSet<u8>,
    hook: bool,
    commands: Vec<Command>,
    /// Keys held down before the engine started, so it never saw them go down.
    unseen: BTreeSet<u16>,
    /// Alt and Win keys that went down in Windows with no other key down since.
    lone: BTreeSet<u16>,
    lone_taps: Vec<String>,
    /// Windows key taps Rekey sent on purpose to open Start: a press and its release in a row.
    start_taps: usize,
    /// Shell shortcuts that reached Windows in Active mode without the user asking for them.
    shortcuts: Vec<String>,
    /// Whether a switched-off group gives Cmd shortcuts back to Windows as Win shortcuts.
    win_shortcuts_allowed: bool,
    /// Whether the user's release may pass through for a modifier Windows doesn't see down,
    /// as when another program released a key the user still holds. Rekey itself never
    /// sends such a release.
    loose_releases: bool,
    /// Keys Rekey's outputs pressed since the last clear.
    rekey_downs: BTreeSet<u16>,
}

impl Sim {
    fn new() -> Self {
        Self::with(Groups::default(), LangHotkey::CtrlShift)
    }

    fn with(groups: Groups, lang: LangHotkey) -> Self {
        Self {
            engine: Engine::new(groups, lang),
            ctx: Context::default(),
            physical: BTreeSet::new(),
            windows: BTreeSet::new(),
            mouse: BTreeSet::new(),
            hook: false,
            commands: Vec::new(),
            unseen: BTreeSet::new(),
            lone: BTreeSet::new(),
            lone_taps: Vec::new(),
            start_taps: 0,
            shortcuts: Vec::new(),
            win_shortcuts_allowed: false,
            loose_releases: false,
            rekey_downs: BTreeSet::new(),
        }
        .groups(groups)
    }

    fn groups(mut self, groups: Groups) -> Self {
        self.set_groups(groups);
        self
    }

    fn set_groups(&mut self, groups: Groups) {
        self.engine.set_groups(groups);
        self.win_shortcuts_allowed |= !(groups.cmd_as_ctrl
            && groups.text_navigation
            && groups.apps_windows
            && groups.system
            && groups.win_key_chord);
    }

    fn app(mut self, app: App) -> Self {
        self.ctx.app = app;
        self
    }

    fn event(&mut self, event: KeyEvent) -> Decision {
        if event.down {
            self.physical.insert(event.vk);
        } else {
            self.physical.remove(&event.vk);
        }
        // An injected tap of the same key may already have released a non-modifier in Windows.
        let modifier = rekey_core::ModKeys::from_vk(event.vk).is_some();
        let unseen = self.unseen.remove(&event.vk);
        let lenient = !event.down && (unseen || !modifier);
        self.feed(event, lenient)
    }

    fn feed(&mut self, event: KeyEvent, lenient: bool) -> Decision {
        let decision = self.engine.on_key(event, &self.ctx);
        // The user's own AltGr tap, whether passed or sent again after other outputs.
        if event.vk == keys::RMENU {
            self.lone.remove(&event.vk);
        }
        let passed = Output::Key {
            vk: event.vk,
            down: event.down,
        };
        match &decision {
            Decision::Pass => {
                self.windows_key(event.vk, event.down, lenient || self.loose_releases);
            }
            // The event itself, sent again after outputs that went ahead of it.
            Decision::Swallow(outputs)
                if !event.down
                    && ModKeys::from_vk(event.vk).is_some()
                    && outputs.last() == Some(&passed) =>
            {
                self.apply(&outputs[..outputs.len() - 1], lenient);
                self.windows_key(event.vk, false, lenient || self.loose_releases);
            }
            Decision::Swallow(outputs) => self.apply(outputs, lenient),
        }
        decision
    }

    fn press(&mut self, vk: u16) -> Decision {
        self.event(KeyEvent {
            vk,
            scan: 0,
            down: true,
        })
    }

    fn release(&mut self, vk: u16) -> Decision {
        self.event(KeyEvent {
            vk,
            scan: 0,
            down: false,
        })
    }

    /// Right Alt on an `AltGr` layout, which Windows wraps in a left Ctrl of its own.
    fn altgr(&mut self, down: bool) -> Vec<Decision> {
        let fake = KeyEvent {
            vk: keys::LCONTROL,
            scan: keys::ALTGR_FAKE_CTRL_SCAN,
            down,
        };
        let altgr = KeyEvent {
            vk: keys::RMENU,
            scan: 0x38,
            down,
        };
        if down {
            self.physical.insert(keys::RMENU);
            vec![self.feed(fake, false), self.feed(altgr, false)]
        } else {
            self.physical.remove(&keys::RMENU);
            vec![self.feed(altgr, false), self.feed(fake, true)]
        }
    }

    /// A key another program sends, which reaches Windows unchanged. A Windows key from it
    /// is the program's own, so neither the key nor a lone tap of it counts against Rekey.
    fn other(&mut self, vk: u16, down: bool) {
        self.engine
            .on_other_program_key(KeyEvent { vk, scan: 0, down });
        if down {
            self.lone.retain(|key| *key == vk);
            self.windows.insert(vk);
        } else {
            self.lone.remove(&vk);
            self.windows.remove(&vk);
        }
    }

    /// A key held down before the engine started.
    fn hold_unseen(&mut self, vk: u16) {
        self.physical.insert(vk);
        self.windows.insert(vk);
        self.unseen.insert(vk);
    }

    fn mouse(&mut self, button: MouseButton, down: bool) -> Decision {
        let decision = self.engine.on_mouse_button(button, down);
        match &decision {
            Decision::Pass => self.windows_mouse(button, down),
            Decision::Swallow(outputs) => self.apply(outputs, false),
        }
        decision
    }

    /// Changes the mode the way the daemon does, releasing injected keys when a pause starts.
    fn set_mode(&mut self, mode: Mode) -> Vec<Output> {
        let pausing = self.ctx.mode == Mode::Active && mode != Mode::Active;
        self.ctx.mode = mode;
        if !pausing {
            return Vec::new();
        }
        let outputs = self.engine.release_injected();
        self.apply(&outputs, false);
        outputs
    }

    /// Focus moves to an elevated window. Windows drops the releases Rekey sends there.
    fn enter_elevated(&mut self) -> Vec<Output> {
        let active = self.ctx.mode == Mode::Active;
        self.ctx.mode = Mode::Elevated;
        if active {
            self.engine.enter_elevated()
        } else {
            Vec::new()
        }
    }

    /// A key typed into an elevated window, which Windows gets without calling the hook.
    fn blind(&mut self, vk: u16, down: bool) {
        if down {
            self.physical.insert(vk);
            self.windows.insert(vk);
        } else {
            self.physical.remove(&vk);
            self.windows.remove(&vk);
        }
        self.lone.clear();
    }

    /// Focus leaves the elevated window, and the hook thread resyncs the engine.
    fn leave_elevated(&mut self, mode: Mode) -> Vec<Output> {
        self.ctx.mode = mode;
        let physical = self
            .physical
            .iter()
            .filter_map(|vk| rekey_core::ModKeys::from_vk(*vk))
            .fold(rekey_core::ModKeys::NONE, |all, one| all | one);
        let caps = self.physical.contains(&keys::CAPITAL);
        let windows = self.windows.clone();
        let outputs = self
            .engine
            .resync(physical, caps, |vk| windows.contains(&vk));
        self.apply(&outputs, false);
        outputs
    }

    /// A key released on the secure desktop, where the hook doesn't run.
    fn release_unseen(&mut self, vk: u16) {
        self.physical.remove(&vk);
        self.windows.remove(&vk);
        self.unseen.remove(&vk);
    }

    fn reset(&mut self) -> Vec<Output> {
        let outputs = self.engine.reset(self.ctx.mode);
        self.apply(&outputs, true);
        outputs
    }

    /// A reset while an elevated window has focus, as when a keyboard reconnects. Windows
    /// drops the keys it releases, and only its commands take effect.
    fn reset_in_elevated(&mut self) {
        let commands: Vec<Output> = self
            .engine
            .reset(Mode::Elevated)
            .into_iter()
            .filter(|output| matches!(output, Output::Command(_)))
            .collect();
        self.apply(&commands, true);
    }

    fn apply(&mut self, outputs: &[Output], lenient: bool) {
        let mut previous = None;
        for output in outputs {
            if let Output::Key { vk, down: false } = *output
                && previous == Some(kd(vk))
                && (vk == keys::LWIN || vk == keys::RWIN)
            {
                self.lone.remove(&vk);
                self.start_taps += 1;
            }
            previous = Some(*output);
            match *output {
                // Two held keys can map to one target, so an injected key may already be up.
                Output::Key { vk, down } => {
                    if down {
                        self.rekey_downs.insert(vk);
                    }
                    let modifier = rekey_core::ModKeys::from_vk(vk).is_some();
                    self.windows_key(vk, down, lenient || !modifier);
                }
                Output::Mouse { button, down } => self.windows_mouse(button, down),
                Output::Command(Command::MouseHook(on)) => {
                    assert_ne!(self.hook, on, "mouse hook switched {on} twice");
                    self.hook = on;
                }
                Output::Command(command) => self.commands.push(command),
            }
        }
    }

    fn windows_key(&mut self, vk: u16, down: bool, lenient: bool) {
        if down {
            if matches!(self.ctx.mode, Mode::Active | Mode::Elevated) {
                self.check_shortcut(vk);
            }
            self.lone.retain(|key| *key == vk);
            if MENU_KEYS.contains(&vk) && !self.windows.contains(&vk) {
                self.lone.insert(vk);
            }
            self.windows.insert(vk);
        } else {
            assert!(
                self.windows.remove(&vk) || lenient,
                "{vk:#x} released but Windows doesn't see it down"
            );
            if self.lone.remove(&vk) && self.ctx.mode == Mode::Active {
                self.lone_taps.push(format!("{vk:#x}"));
            }
        }
    }

    /// Records a key going down in Windows that opens something the user didn't ask for.
    fn check_shortcut(&mut self, vk: u16) {
        if rekey_core::ModKeys::from_vk(vk).is_some() || vk == keys::DUMMY {
            return;
        }
        let win = self.windows.contains(&keys::LWIN) || self.windows.contains(&keys::RWIN);
        let ctrl =
            |set: &BTreeSet<u16>| set.contains(&keys::LCONTROL) || set.contains(&keys::RCONTROL);
        let shift = self.windows.contains(&keys::LSHIFT) || self.windows.contains(&keys::RSHIFT);
        let alt = self.windows.contains(&keys::LMENU) || self.windows.contains(&keys::RMENU);
        let cmd_held = self.physical.contains(&keys::LWIN) || self.physical.contains(&keys::RWIN);
        let user_ctrl = ctrl(&self.physical);
        let documented_win = [letter('S'), keys::SNAPSHOT, keys::OEM_PERIOD];
        let found = if win && (vk == keys::F11 || vk == letter('G')) {
            Some("Win+F11 or Win+G")
        } else if win && !user_ctrl && !documented_win.contains(&vk) && !self.win_shortcuts_allowed
        {
            Some("a Win shortcut without Ctrl+Cmd")
        } else if vk == keys::ESCAPE && ctrl(&self.windows) && !shift && !alt && !user_ctrl {
            Some("Ctrl+Esc")
        } else if vk == keys::F11 && cmd_held && !ctrl(&self.windows) && !shift && !alt {
            Some("a bare F11 with Cmd down")
        } else {
            None
        };
        if let Some(what) = found {
            self.shortcuts
                .push(format!("{what}: {vk:#x} with {:x?}", self.windows));
        }
    }

    fn windows_mouse(&mut self, button: MouseButton, down: bool) {
        let id = button as u8;
        if down {
            self.mouse.insert(id);
        } else {
            assert!(self.mouse.remove(&id), "{button:?} released but not down");
        }
    }

    fn windows(&self) -> Vec<u16> {
        self.windows.iter().copied().collect()
    }

    fn assert_idle(&self) {
        assert!(
            self.windows.is_empty(),
            "Windows still sees {:x?}",
            self.windows
        );
        assert!(self.mouse.is_empty(), "a mouse button is stuck");
        assert!(!self.hook, "the mouse hook is still on");
        assert!(!self.engine.cmd_held());
        assert_eq!(
            self.lone_taps,
            Vec::<String>::new(),
            "Alt or Win tapped alone"
        );
        assert_eq!(
            self.shortcuts,
            Vec::<String>::new(),
            "a shell shortcut fired"
        );
    }
}

#[test]
fn only_marked_or_uninjected_events_count_as_rekeys_or_typed() {
    let marker = rekey_core::engine::MARKER;
    let tag = 0xE2E0_0001;
    let default = Sources::default();
    assert_eq!(default.of(true, marker), Source::Rekey);
    assert_eq!(default.of(false, marker), Source::Rekey);
    assert_eq!(
        default.of(false, 0),
        Source::Typed,
        "a keyboard, virtual ones included"
    );
    assert_eq!(default.of(true, 0), Source::OtherProgram);
    assert_eq!(default.of(true, tag), Source::OtherProgram);
    let remap = Sources {
        remap_other_programs: true,
        typed_tag: None,
    };
    assert_eq!(remap.of(true, 0), Source::Typed);
    assert_eq!(remap.of(true, marker), Source::Rekey);
    let live_check = Sources {
        remap_other_programs: false,
        typed_tag: Some(tag),
    };
    assert_eq!(live_check.of(true, tag), Source::Typed);
    assert_eq!(live_check.of(true, tag + 1), Source::OtherProgram);
}

#[test]
fn another_programs_win_tab_never_becomes_cmd() {
    let mut sim = Sim::new();
    sim.other(keys::LWIN, true);
    sim.other(keys::TAB, true);
    assert!(!sim.engine.cmd_held());
    sim.other(keys::TAB, false);
    sim.other(keys::LWIN, false);
    assert_eq!(sim.press(C), Decision::Pass);
    assert_eq!(sim.release(C), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn a_held_cmd_survives_another_programs_keys() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.other(keys::TAB, true);
    sim.other(keys::TAB, false);
    sim.other(keys::LWIN, true);
    sim.other(keys::LWIN, false);
    assert!(sim.engine.cmd_held());
    assert_eq!(sim.press(C), swallow([kd(keys::LCONTROL), kd(C)]));
    sim.release(C);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn ctrl_comes_back_after_another_program_releases_it_mid_cmd() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(C);
    sim.release(C);
    sim.other(keys::LCONTROL, true);
    sim.other(keys::LCONTROL, false);
    assert_eq!(sim.windows(), Vec::<u16>::new());
    assert_eq!(sim.press(V), swallow([kd(keys::LCONTROL), kd(V)]));
    assert_eq!(sim.release(V), swallow([ku(V)]));
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn a_held_shift_comes_back_after_another_program_releases_it() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(keys::LSHIFT), Decision::Pass);
    sim.other(keys::LSHIFT, true);
    sim.other(keys::LSHIFT, false);
    assert_eq!(sim.press(T), swallow([kd(keys::LSHIFT), kd(T)]));
    assert_eq!(sim.release(T), swallow([ku(T)]));
    assert_eq!(sim.release(keys::LSHIFT), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn another_programs_key_under_option_counts_as_touching_it() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(keys::LMENU), Decision::Pass);
    sim.other(keys::TAB, true);
    sim.other(keys::TAB, false);
    assert_eq!(
        sim.release(keys::LMENU),
        Decision::Pass,
        "no dummy key needed"
    );
    sim.assert_idle();
}

#[test]
fn ctrl_cmd_tap_opens_start() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(keys::LCONTROL), Decision::Pass);
    assert_eq!(sim.press(keys::LWIN), swallow([HOOK_ON]));
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([
            ku(keys::LCONTROL),
            kd(keys::LWIN),
            ku(keys::LWIN),
            kd(keys::LCONTROL),
            HOOK_OFF
        ])
    );
    assert_eq!(sim.release(keys::LCONTROL), Decision::Pass);
    assert_eq!(sim.start_taps, 1);
    sim.assert_idle();
}

#[test]
fn ctrl_cmd_tap_opens_start_whichever_goes_first_or_up_first() {
    let mut sim = Sim::new();
    sim.press(keys::RCONTROL);
    sim.press(keys::RWIN);
    assert_eq!(sim.release(keys::RCONTROL), Decision::Pass);
    assert_eq!(
        sim.release(keys::RWIN),
        swallow([kd(keys::LWIN), ku(keys::LWIN), HOOK_OFF])
    );
    sim.press(keys::LWIN);
    assert_eq!(sim.press(keys::LCONTROL), Decision::Pass);
    assert_eq!(sim.release(keys::LCONTROL), Decision::Pass);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([kd(keys::LWIN), ku(keys::LWIN), HOOK_OFF])
    );
    assert_eq!(sim.start_taps, 2);
    sim.assert_idle();
}

#[test]
fn ctrl_cmd_with_anything_else_opens_no_start() {
    let mut sim = Sim::new();
    sim.press(keys::LCONTROL);
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(R),
        swallow([ku(keys::LCONTROL), kd(keys::LWIN), kd(R)])
    );
    sim.release(R);
    sim.release(keys::LWIN);
    sim.release(keys::LCONTROL);

    sim.press(keys::LCONTROL);
    sim.press(keys::LWIN);
    sim.mouse(MouseButton::Left, true);
    sim.mouse(MouseButton::Left, false);
    sim.release(keys::LWIN);
    sim.release(keys::LCONTROL);

    sim.press(keys::LCONTROL);
    sim.press(keys::LSHIFT);
    sim.press(keys::LWIN);
    sim.release(keys::LWIN);
    sim.release(keys::LSHIFT);
    sim.release(keys::LCONTROL);

    sim.press(keys::LWIN);
    sim.press(keys::LSHIFT);
    sim.press(keys::LCONTROL);
    sim.release(keys::LCONTROL);
    sim.release(keys::LSHIFT);
    sim.release(keys::LWIN);

    sim.press(keys::LCONTROL);
    sim.press(keys::LWIN);
    sim.other(keys::TAB, true);
    sim.other(keys::TAB, false);
    sim.release(keys::LWIN);
    sim.release(keys::LCONTROL);

    assert_eq!(sim.press(keys::LWIN), swallow([HOOK_ON]));
    assert_eq!(sim.release(keys::LWIN), swallow([HOOK_OFF]), "Cmd alone");
    assert_eq!(sim.start_taps, 0);
    sim.assert_idle();
}

#[test]
fn ctrl_cmd_tap_follows_the_win_key_chord_group() {
    let mut sim = sim_without("win_key_chord");
    sim.press(keys::LCONTROL);
    sim.press(keys::LWIN);
    assert_eq!(sim.release(keys::LWIN), swallow([HOOK_OFF]));
    sim.release(keys::LCONTROL);
    assert_eq!(sim.start_taps, 0);
    sim.assert_idle();

    let mut sim = sim_without("cmd_as_ctrl");
    sim.press(keys::LCONTROL);
    assert_eq!(
        sim.press(keys::LWIN),
        swallow([HOOK_ON]),
        "the mouse hook watches for a click"
    );
    assert_eq!(sim.mouse(MouseButton::Left, true), Decision::Pass);
    sim.mouse(MouseButton::Left, false);
    assert_eq!(sim.release(keys::LWIN), swallow([HOOK_OFF]));
    sim.release(keys::LCONTROL);
    assert_eq!(sim.start_taps, 0);
    sim.assert_idle();
}

#[test]
fn cmd_c_sends_ctrl_c() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(keys::LWIN), swallow([HOOK_ON]));
    assert_eq!(sim.press(C), swallow([kd(keys::LCONTROL), kd(C)]));
    assert_eq!(sim.release(C), swallow([ku(C)]));
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn cmd_c_then_cmd_v_injects_ctrl_once() {
    let mut sim = Sim::new();
    sim.press(keys::RWIN);
    assert_eq!(sim.press(C), swallow([kd(keys::LCONTROL), kd(C)]));
    sim.release(C);
    assert_eq!(sim.press(V), Decision::Pass);
    assert_eq!(sim.windows(), vec![V, keys::LCONTROL]);
    assert_eq!(sim.release(V), Decision::Pass);
    assert_eq!(
        sim.release(keys::RWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn cmd_shift_t_keeps_shift() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    assert_eq!(sim.press(keys::LSHIFT), Decision::Pass);
    assert_eq!(sim.press(T), swallow([kd(keys::LCONTROL), kd(T)]));
    assert_eq!(sim.windows(), vec![T, keys::LSHIFT, keys::LCONTROL]);
    sim.release(T);
    assert_eq!(sim.release(keys::LSHIFT), Decision::Pass);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn cmd_tab_holds_alt_until_cmd_comes_up() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(keys::TAB),
        swallow([kd(keys::LMENU), kd(keys::TAB)])
    );
    assert_eq!(sim.release(keys::TAB), swallow([ku(keys::TAB)]));
    assert_eq!(sim.press(keys::TAB), Decision::Pass);
    assert_eq!(sim.release(keys::TAB), Decision::Pass);
    assert_eq!(sim.windows(), vec![keys::LMENU]);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LMENU), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn cmd_left_goes_to_line_start() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    assert_eq!(sim.press(keys::LEFT), swallow([kd(keys::HOME)]));
    assert_eq!(sim.release(keys::LEFT), swallow([ku(keys::HOME)]));
    sim.press(keys::RSHIFT);
    assert_eq!(sim.press(keys::LEFT), swallow([kd(keys::HOME)]));
    assert_eq!(sim.windows(), vec![keys::HOME, keys::RSHIFT]);
    sim.release(keys::LEFT);
    sim.release(keys::RSHIFT);
    assert_eq!(sim.release(keys::LWIN), swallow([HOOK_OFF]));
    sim.assert_idle();
}

#[test]
fn cmd_backspace_deletes_to_line_start() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(keys::BACK),
        swallow([
            kd(keys::LSHIFT),
            kd(keys::HOME),
            ku(keys::HOME),
            ku(keys::LSHIFT),
            kd(keys::BACK),
            ku(keys::BACK),
        ])
    );
    assert_eq!(sim.release(keys::BACK), swallow([]));
    assert_eq!(sim.release(keys::LWIN), swallow([HOOK_OFF]));
    sim.assert_idle();
}

#[test]
fn cmd_alone_sends_nothing() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(keys::LWIN), swallow([HOOK_ON]));
    assert_eq!(sim.press(keys::LWIN), swallow([]));
    assert_eq!(sim.release(keys::LWIN), swallow([HOOK_OFF]));
    sim.assert_idle();
}

#[test]
fn both_cmds_share_one_layer() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(keys::LWIN), swallow([HOOK_ON]));
    assert_eq!(sim.press(keys::RWIN), swallow([]));
    sim.press(C);
    sim.release(C);
    assert_eq!(sim.release(keys::LWIN), swallow([]));
    assert!(sim.engine.cmd_held());
    assert_eq!(
        sim.release(keys::RWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn mapped_key_released_after_cmd() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(C);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    assert_eq!(sim.release(C), swallow([ku(C)]));
    sim.assert_idle();
}

#[test]
fn auto_repeat_repeats_the_target() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    for _ in 0..3 {
        assert_eq!(sim.press(keys::LEFT), swallow([kd(keys::HOME)]));
    }
    assert_eq!(sim.release(keys::LEFT), swallow([ku(keys::HOME)]));
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn repeat_after_cmd_comes_up_switches_back_to_the_key() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(keys::LEFT);
    sim.release(keys::LWIN);
    assert_eq!(
        sim.press(keys::LEFT),
        swallow([ku(keys::HOME), kd(keys::LEFT)])
    );
    assert_eq!(sim.press(keys::LEFT), Decision::Pass);
    assert_eq!(sim.release(keys::LEFT), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn ctrl_cmd_q_locks_once_while_repeating() {
    let mut sim = Sim::new();
    sim.press(keys::LCONTROL);
    sim.press(keys::LWIN);
    assert_eq!(sim.press(Q), swallow([Output::Command(Command::Lock)]));
    assert_eq!(sim.press(Q), swallow([]));
    assert_eq!(sim.press(Q), swallow([]));
    assert_eq!(sim.release(Q), swallow([]));
    assert_eq!(sim.commands, vec![Command::Lock]);
    sim.release(keys::LWIN);
    sim.release(keys::LCONTROL);
    sim.assert_idle();
}

#[test]
fn ctrl_cmd_r_sends_win_r() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(keys::LCONTROL), Decision::Pass);
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(R),
        swallow([ku(keys::LCONTROL), kd(keys::LWIN), kd(R)])
    );
    assert_eq!(sim.release(R), swallow([ku(R)]));
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LWIN), kd(keys::LCONTROL), HOOK_OFF])
    );
    assert_eq!(sim.release(keys::LCONTROL), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn ctrl_cmd_f_sends_f11_after_cmd_comes_up() {
    let mut sim = Sim::new();
    sim.press(keys::LCONTROL);
    sim.press(keys::LWIN);
    assert_eq!(sim.press(F), swallow([]));
    assert_eq!(sim.release(F), swallow([]));
    assert_eq!(sim.windows(), vec![keys::LCONTROL]);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([
            ku(keys::LCONTROL),
            kd(keys::F11),
            ku(keys::F11),
            kd(keys::LCONTROL),
            HOOK_OFF
        ])
    );
    assert_eq!(sim.release(keys::LCONTROL), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn ctrl_cmd_f_with_cmd_released_first() {
    let mut sim = Sim::new();
    sim.press(keys::LCONTROL);
    sim.press(keys::LWIN);
    sim.press(F);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([
            ku(keys::LCONTROL),
            kd(keys::F11),
            ku(keys::F11),
            kd(keys::LCONTROL),
            HOOK_OFF
        ])
    );
    assert_eq!(sim.release(F), swallow([]));
    sim.release(keys::LCONTROL);
    sim.assert_idle();
}

#[test]
fn ctrl_cmd_f_repeat_queues_one_tap() {
    let mut sim = Sim::new();
    sim.press(keys::RCONTROL);
    sim.press(keys::RWIN);
    for _ in 0..3 {
        assert_eq!(sim.press(F), swallow([]));
    }
    sim.release(F);
    sim.release(keys::RCONTROL);
    assert_eq!(
        sim.release(keys::RWIN),
        swallow([kd(keys::F11), ku(keys::F11), HOOK_OFF])
    );
    assert_eq!(sim.press(keys::RWIN), swallow([HOOK_ON]));
    assert_eq!(
        sim.release(keys::RWIN),
        swallow([HOOK_OFF]),
        "the tap went out once"
    );
    sim.assert_idle();
}

#[test]
fn cmd_f11_stays_ctrl_f11() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(keys::F11),
        swallow([kd(keys::LCONTROL), kd(keys::F11)])
    );
    sim.release(keys::F11);
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn cmd_shift_3_takes_shift_away_and_back() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(keys::LSHIFT);
    assert_eq!(
        sim.press(keys::KEY_3),
        swallow([ku(keys::LSHIFT), kd(keys::LWIN), kd(keys::SNAPSHOT)])
    );
    assert_eq!(
        sim.press(keys::LSHIFT),
        swallow([]),
        "Shift's repeat stays out"
    );
    assert_eq!(sim.release(keys::KEY_3), swallow([ku(keys::SNAPSHOT)]));
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LWIN), kd(keys::LSHIFT), HOOK_OFF])
    );
    assert_eq!(sim.release(keys::LSHIFT), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn cmd_option_i_opens_dev_tools() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    assert_eq!(sim.press(keys::LMENU), Decision::Pass);
    assert_eq!(
        sim.press(I),
        with_dummy([ku(keys::LMENU), kd(keys::LSHIFT), kd(keys::LCONTROL), kd(I)])
    );
    sim.release(I);
    assert_eq!(sim.release(keys::LMENU), swallow([]));
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LSHIFT), ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn cmd_up_under_option_keeps_the_users_alt() {
    let mut sim = Sim::new();
    sim.press(keys::LMENU);
    sim.press(keys::LWIN);
    assert_eq!(sim.press(K), swallow([kd(keys::LCONTROL), kd(K)]));
    sim.release(K);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    assert_eq!(sim.windows(), vec![keys::LMENU]);
    assert_eq!(sim.release(keys::LMENU), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn cmd_up_under_option_restores_the_alt_a_chord_took() {
    let mut sim = Sim::new();
    sim.press(keys::LMENU);
    sim.press(keys::LWIN);
    sim.press(I);
    sim.release(I);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([
            ku(keys::LSHIFT),
            ku(keys::LCONTROL),
            kd(keys::LMENU),
            HOOK_OFF
        ])
    );
    assert_eq!(
        sim.release(keys::LMENU),
        with_dummy([ku(keys::LMENU)]),
        "Option alone after Cmd skips the menu bar"
    );
    sim.assert_idle();
}

#[test]
fn option_left_moves_by_word() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(keys::LMENU), Decision::Pass);
    assert_eq!(
        sim.press(keys::LEFT),
        with_dummy([ku(keys::LMENU), kd(keys::LCONTROL), kd(keys::LEFT)])
    );
    assert_eq!(sim.press(keys::LEFT), Decision::Pass);
    assert_eq!(sim.release(keys::LEFT), Decision::Pass);
    assert_eq!(sim.release(keys::LMENU), swallow([ku(keys::LCONTROL)]));
    sim.assert_idle();
}

#[test]
fn option_shift_up_selects_by_paragraph() {
    let mut sim = Sim::new();
    sim.press(keys::LMENU);
    sim.press(keys::LSHIFT);
    assert_eq!(
        sim.press(keys::UP),
        with_dummy([ku(keys::LMENU), kd(keys::LCONTROL), kd(keys::UP)])
    );
    assert_eq!(sim.windows(), vec![keys::UP, keys::LSHIFT, keys::LCONTROL]);
    sim.release(keys::UP);
    assert_eq!(sim.release(keys::LMENU), swallow([ku(keys::LCONTROL)]));
    assert_eq!(sim.release(keys::LSHIFT), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn option_e_types_through_altgr() {
    let mut sim = Sim::new();
    sim.press(keys::LMENU);
    assert_eq!(
        sim.press(E),
        with_dummy([ku(keys::LMENU), kd(keys::RMENU), kd(E)])
    );
    assert_eq!(sim.release(E), swallow([ku(E)]));
    assert_eq!(sim.release(keys::LMENU), swallow([ku(keys::RMENU)]));
    sim.assert_idle();
}

#[test]
fn option_tapped_alone_skips_the_menu_bar() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(keys::LMENU), Decision::Pass);
    assert_eq!(sim.press(keys::LMENU), swallow([]));
    assert_eq!(sim.release(keys::LMENU), with_dummy([ku(keys::LMENU)]));
    sim.assert_idle();
}

#[test]
fn option_tab_and_option_up_stay_alt() {
    let mut sim = Sim::new();
    sim.press(keys::LMENU);
    assert_eq!(sim.press(keys::TAB), Decision::Pass);
    assert_eq!(sim.release(keys::TAB), Decision::Pass);
    assert_eq!(sim.press(keys::UP), Decision::Pass);
    assert_eq!(sim.release(keys::UP), Decision::Pass);
    assert_eq!(sim.release(keys::LMENU), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn ctrl_option_key_passes() {
    let mut sim = Sim::new();
    sim.press(keys::LCONTROL);
    sim.press(keys::LMENU);
    assert_eq!(sim.press(E), Decision::Pass);
    sim.release(E);
    assert_eq!(sim.release(keys::LMENU), Decision::Pass);
    sim.release(keys::LCONTROL);
    sim.assert_idle();
}

#[test]
fn capslock_sends_the_language_hot_key() {
    let cases = [
        (
            LangHotkey::CtrlShift,
            swallow([
                kd(keys::LCONTROL),
                kd(keys::LSHIFT),
                ku(keys::LSHIFT),
                ku(keys::LCONTROL),
            ]),
        ),
        (
            LangHotkey::AltShift,
            swallow([
                kd(keys::LMENU),
                kd(keys::LSHIFT),
                ku(keys::LSHIFT),
                kd(keys::DUMMY),
                ku(keys::DUMMY),
                ku(keys::LMENU),
            ]),
        ),
        (
            LangHotkey::None,
            swallow([Output::Command(Command::SwitchLanguage)]),
        ),
    ];
    for (lang, want) in cases {
        let mut sim = Sim::with(Groups::default(), lang);
        assert_eq!(sim.press(keys::CAPITAL), want, "{lang:?}");
        assert_eq!(sim.press(keys::CAPITAL), swallow([]), "{lang:?}");
        assert_eq!(sim.release(keys::CAPITAL), swallow([]), "{lang:?}");
        sim.assert_idle();
    }
}

#[test]
fn capslock_with_a_modifier_down_asks_windows_directly() {
    let mut sim = Sim::new();
    sim.press(keys::RSHIFT);
    assert_eq!(
        sim.press(keys::CAPITAL),
        swallow([Output::Command(Command::SwitchLanguage)])
    );
    sim.release(keys::CAPITAL);
    sim.release(keys::RSHIFT);
    sim.assert_idle();
}

/// The hot key's own Shift or Alt release would let go of the program's key too, since
/// Windows keeps one state per key.
#[test]
fn capslock_asks_windows_directly_while_another_program_holds_a_modifier() {
    for (lang, held) in [
        (LangHotkey::CtrlShift, keys::LSHIFT),
        (LangHotkey::CtrlShift, keys::LCONTROL),
        (LangHotkey::AltShift, keys::LMENU),
        (LangHotkey::AltShift, keys::RSHIFT),
    ] {
        let mut sim = Sim::with(Groups::default(), lang);
        sim.other(held, true);
        assert_eq!(
            sim.press(keys::CAPITAL),
            swallow([Output::Command(Command::SwitchLanguage)]),
            "{lang:?} with {held:#x}"
        );
        sim.release(keys::CAPITAL);
        assert_eq!(sim.windows(), vec![held], "{lang:?}");
        sim.other(held, false);
        sim.assert_idle();
    }
}

#[test]
fn capslock_sends_the_hot_key_again_once_the_program_lets_go() {
    let mut sim = Sim::new();
    sim.other(keys::LSHIFT, true);
    sim.other(keys::LSHIFT, false);
    assert_eq!(
        sim.press(keys::CAPITAL),
        swallow([
            kd(keys::LCONTROL),
            kd(keys::LSHIFT),
            ku(keys::LSHIFT),
            ku(keys::LCONTROL),
        ])
    );
    sim.release(keys::CAPITAL);
    sim.assert_idle();
}

#[test]
fn capslock_sends_the_hot_key_once_the_users_release_let_go_of_the_programs_shift() {
    let mut sim = Sim::new();
    sim.press(keys::LSHIFT);
    sim.other(keys::LSHIFT, true);
    assert_eq!(sim.release(keys::LSHIFT), Decision::Pass);
    assert_eq!(sim.windows(), Vec::<u16>::new());
    assert_eq!(
        sim.press(keys::CAPITAL),
        swallow([
            kd(keys::LCONTROL),
            kd(keys::LSHIFT),
            ku(keys::LSHIFT),
            ku(keys::LCONTROL),
        ])
    );
    sim.release(keys::CAPITAL);
    sim.assert_idle();
}

#[test]
fn capslock_sends_the_hot_key_after_an_admin_window_once_the_programs_shift_is_gone() {
    let mut sim = Sim::new();
    sim.other(keys::LSHIFT, true);
    sim.enter_elevated();
    // The program lets go while the hook can't see it.
    sim.windows.remove(&keys::LSHIFT);
    sim.leave_elevated(Mode::Active);
    assert_ne!(
        sim.press(keys::CAPITAL),
        swallow([Output::Command(Command::SwitchLanguage)])
    );
    sim.release(keys::CAPITAL);
    sim.assert_idle();
}

#[test]
fn ctrl_capslock_toggles_capslock() {
    let mut sim = Sim::new();
    sim.press(keys::RCONTROL);
    assert_eq!(
        sim.press(keys::CAPITAL),
        swallow([kd(keys::CAPITAL), ku(keys::CAPITAL)])
    );
    assert_eq!(sim.release(keys::CAPITAL), swallow([]));
    sim.release(keys::RCONTROL);
    sim.assert_idle();
}

#[test]
fn explorer_cmd_up_opens_the_parent_folder() {
    let mut sim = Sim::new().app(App::Explorer);
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(keys::UP),
        swallow([kd(keys::LMENU), kd(keys::UP)])
    );
    assert_eq!(sim.release(keys::UP), swallow([ku(keys::UP)]));
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LMENU), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn terminal_cmd_c_copies() {
    let mut sim = Sim::new().app(App::Terminal);
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(C),
        swallow([kd(keys::LSHIFT), kd(keys::LCONTROL), kd(C)])
    );
    sim.release(C);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LSHIFT), ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn excluded_mode_passes_cmd_and_option_but_switches_language() {
    let mut sim = Sim::new();
    sim.set_mode(Mode::Excluded);
    assert_eq!(sim.press(keys::LWIN), Decision::Pass);
    assert_eq!(sim.press(keys::LWIN), Decision::Pass);
    assert_eq!(sim.press(C), Decision::Pass);
    sim.release(C);
    assert_eq!(sim.release(keys::LWIN), Decision::Pass);
    assert_eq!(sim.press(keys::LMENU), Decision::Pass);
    assert_eq!(sim.press(E), Decision::Pass);
    sim.release(E);
    assert_eq!(sim.release(keys::LMENU), Decision::Pass);
    assert_eq!(sim.press(keys::LMENU), Decision::Pass);
    assert_eq!(
        sim.release(keys::LMENU),
        Decision::Pass,
        "an excluded app sees a plain Alt tap"
    );
    assert_ne!(sim.press(keys::CAPITAL), Decision::Pass);
    assert_eq!(sim.release(keys::CAPITAL), swallow([]));
    sim.assert_idle();
}

#[test]
fn off_mode_passes_everything() {
    let mut sim = Sim::new();
    sim.set_mode(Mode::Off);
    for vk in [keys::CAPITAL, keys::LWIN, C, keys::LMENU, E, keys::LCONTROL] {
        assert_eq!(sim.press(vk), Decision::Pass, "{vk:#x}");
    }
    for vk in [keys::CAPITAL, keys::LWIN, C, keys::LMENU, E, keys::LCONTROL] {
        assert_eq!(sim.release(vk), Decision::Pass, "{vk:#x}");
    }
    sim.assert_idle();
}

#[test]
fn groups_switched_off() {
    let groups = Groups {
        text_navigation: false,
        language_switch: false,
        ..Groups::default()
    };
    let mut sim = Sim::with(groups, LangHotkey::CtrlShift);
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(keys::LEFT),
        swallow([kd(keys::LWIN), kd(keys::LEFT)]),
        "Win+Left snaps the window, as without Rekey"
    );
    sim.release(keys::LEFT);
    sim.release(keys::LWIN);
    assert_eq!(sim.press(keys::CAPITAL), Decision::Pass);
    assert_eq!(sim.release(keys::CAPITAL), Decision::Pass);
    sim.assert_idle();

    let none = Groups {
        cmd_as_ctrl: false,
        text_navigation: false,
        apps_windows: false,
        system: false,
        win_key_chord: false,
        typography: false,
        language_switch: false,
        finder_keys: false,
        terminal_copy: false,
    };
    let mut sim = Sim::with(none, LangHotkey::CtrlShift);
    assert_eq!(sim.press(keys::LWIN), swallow([]));
    assert_eq!(sim.press(C), swallow([kd(keys::LWIN), kd(C)]));
    assert_eq!(sim.release(C), swallow([ku(C)]));
    assert_eq!(sim.mouse(MouseButton::Left, true), Decision::Pass);
    sim.mouse(MouseButton::Left, false);
    assert_eq!(sim.release(keys::LWIN), swallow([ku(keys::LWIN)]));
    sim.press(keys::LMENU);
    assert_eq!(sim.press(E), Decision::Pass);
    sim.release(E);
    sim.release(keys::LMENU);
    sim.assert_idle();
}

/// A config with one group off, loaded as the daemon loads it.
fn sim_without(group: &str) -> Sim {
    let config = Config::parse(&format!("[groups]\n{group} = false\n")).unwrap();
    Sim::with(config.groups, LangHotkey::CtrlShift)
}

#[test]
fn each_group_off_gives_its_keys_back_to_windows() {
    let mut sim = sim_without("apps_windows");
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(keys::SPACE),
        swallow([kd(keys::LWIN), kd(keys::SPACE)]),
        "Win+Space, not Win+S"
    );
    sim.release(keys::SPACE);
    sim.release(keys::LWIN);
    sim.assert_idle();

    let mut sim = sim_without("cmd_as_ctrl");
    sim.press(keys::LWIN);
    assert_eq!(sim.press(C), swallow([kd(keys::LWIN), kd(C)]));
    sim.release(C);
    sim.release(keys::LWIN);
    sim.assert_idle();

    let mut sim = sim_without("text_navigation");
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(keys::LEFT),
        swallow([kd(keys::LWIN), kd(keys::LEFT)])
    );
    sim.release(keys::LEFT);
    sim.release(keys::LWIN);
    sim.assert_idle();

    let mut sim = sim_without("system");
    sim.press(keys::LWIN);
    sim.press(keys::LSHIFT);
    assert_eq!(
        sim.press(keys::KEY_3),
        swallow([kd(keys::LWIN), kd(keys::KEY_3)])
    );
    sim.release(keys::KEY_3);
    sim.release(keys::LSHIFT);
    sim.release(keys::LWIN);
    sim.assert_idle();

    let mut sim = sim_without("win_key_chord");
    sim.press(keys::LCONTROL);
    sim.press(keys::LWIN);
    assert_eq!(sim.press(R), swallow([kd(keys::LWIN), kd(R)]), "Ctrl+Win+R");
    sim.release(R);
    sim.release(keys::LWIN);
    sim.release(keys::LCONTROL);
    sim.assert_idle();

    let mut sim = sim_without("typography");
    sim.press(keys::LMENU);
    assert_eq!(sim.press(E), Decision::Pass, "Alt+E");
    sim.release(E);
    sim.release(keys::LMENU);

    let mut sim = sim_without("language_switch");
    assert_eq!(sim.press(keys::CAPITAL), Decision::Pass);
    sim.release(keys::CAPITAL);

    let mut sim = sim_without("finder_keys").app(App::Explorer);
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(keys::DOWN),
        swallow([kd(keys::LCONTROL), kd(keys::END)]),
        "falls back to the text rows"
    );
    sim.release(keys::DOWN);
    sim.release(keys::LWIN);
    sim.assert_idle();

    let mut sim = sim_without("terminal_copy").app(App::Terminal);
    sim.press(keys::LWIN);
    assert_eq!(sim.press(C), swallow([kd(keys::LCONTROL), kd(C)]));
    sim.release(C);
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn cmd_space_sends_the_launcher_chord_and_keeps_it_through_a_reset() {
    let mut sim = Sim::new();
    let command_palette = rekey_core::rules::chord(rekey_core::Mods::WIN, keys::SPACE);
    sim.engine.set_cmd_space(command_palette);
    sim.win_shortcuts_allowed = true;
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(keys::SPACE),
        swallow([kd(keys::LWIN), kd(keys::SPACE)])
    );
    sim.release(keys::SPACE);
    sim.release(keys::LWIN);
    sim.assert_idle();
    sim.reset();
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(keys::SPACE),
        swallow([kd(keys::LWIN), kd(keys::SPACE)])
    );
    sim.release(keys::SPACE);
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn cmd_click_is_ctrl_click() {
    let mut sim = Sim::new();
    assert_eq!(sim.mouse(MouseButton::Left, true), Decision::Pass);
    sim.mouse(MouseButton::Left, false);
    sim.press(keys::LWIN);
    assert_eq!(
        sim.mouse(MouseButton::Left, true),
        swallow([
            kd(keys::LCONTROL),
            Output::Mouse {
                button: MouseButton::Left,
                down: true
            }
        ])
    );
    assert_eq!(sim.mouse(MouseButton::Left, false), Decision::Pass);
    assert_eq!(sim.mouse(MouseButton::Right, true), Decision::Pass);
    assert_eq!(sim.mouse(MouseButton::Right, false), Decision::Pass);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn altgr_fake_ctrl_and_right_alt_are_ignored() {
    let mut sim = Sim::new();
    let fake = |down| KeyEvent {
        vk: keys::LCONTROL,
        scan: keys::ALTGR_FAKE_CTRL_SCAN,
        down,
    };
    assert_eq!(sim.event(fake(true)), Decision::Pass);
    assert_eq!(sim.press(keys::RMENU), Decision::Pass);
    assert_eq!(sim.press(E), Decision::Pass);
    sim.release(E);
    assert_eq!(sim.event(fake(false)), Decision::Pass);
    assert_eq!(sim.release(keys::RMENU), Decision::Pass);
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(C),
        swallow([kd(keys::LCONTROL), kd(C)]),
        "not a Ctrl+Cmd chord"
    );
    sim.release(C);
    sim.release(keys::LWIN);
    for vk in [keys::SHIFT, keys::CONTROL, keys::MENU] {
        assert_eq!(sim.press(vk), Decision::Pass);
        assert_eq!(sim.release(vk), Decision::Pass);
    }
    sim.assert_idle();
}

#[test]
fn reset_after_lock_forgets_the_chord() {
    let mut sim = Sim::new();
    sim.press(keys::LCONTROL);
    sim.press(keys::LWIN);
    sim.press(Q);
    for vk in [Q, keys::LWIN, keys::LCONTROL] {
        sim.release_unseen(vk);
    }
    assert_eq!(sim.reset(), vec![ku(keys::LCONTROL), HOOK_OFF]);
    sim.assert_idle();
    assert_eq!(sim.press(keys::LWIN), swallow([HOOK_ON]));
    assert_eq!(sim.press(C), swallow([kd(keys::LCONTROL), kd(C)]));
    sim.release(C);
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn reset_releases_mapped_keys() {
    let mut sim = Sim::new();
    sim.press(keys::LMENU);
    sim.press(keys::LWIN);
    assert_eq!(sim.press(C), swallow([kd(keys::LCONTROL), kd(C)]));
    assert_eq!(
        sim.reset(),
        vec![ku(C), ku(keys::LCONTROL), ku(keys::LMENU), HOOK_OFF]
    );
    assert!(sim.windows.is_empty());
}

#[test]
fn pause_mid_hold_releases_and_finishes_the_layer() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(C);
    assert_eq!(sim.set_mode(Mode::Off), vec![ku(keys::LCONTROL)]);
    assert_eq!(sim.release(C), swallow([ku(C)]));
    assert_eq!(sim.press(V), swallow([kd(keys::LCONTROL), kd(V)]));
    sim.release(V);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
    assert_eq!(sim.press(keys::LWIN), Decision::Pass);
    assert_eq!(sim.release(keys::LWIN), Decision::Pass);
}

#[test]
fn raw_cmd_becomes_cmd_back_in_an_app() {
    let mut sim = Sim::new();
    sim.set_mode(Mode::Excluded);
    assert_eq!(sim.press(keys::LWIN), Decision::Pass);
    sim.set_mode(Mode::Active);
    assert_eq!(
        sim.press(letter('L')),
        with_dummy([ku(keys::LWIN), HOOK_ON, kd(keys::LCONTROL), kd(letter('L'))])
    );
    sim.release(letter('L'));
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn raw_cmd_released_in_an_app_skips_start() {
    let mut sim = Sim::new();
    sim.set_mode(Mode::Off);
    sim.press(keys::RWIN);
    sim.set_mode(Mode::Active);
    assert_eq!(sim.release(keys::RWIN), with_dummy([ku(keys::RWIN)]));
    sim.assert_idle();
}

#[test]
fn raw_cmd_joins_the_other_cmd() {
    let mut sim = Sim::new();
    sim.set_mode(Mode::Excluded);
    sim.press(keys::LWIN);
    sim.set_mode(Mode::Active);
    assert_eq!(sim.press(keys::RWIN), with_dummy([ku(keys::LWIN), HOOK_ON]));
    sim.press(keys::LCONTROL);
    assert_eq!(sim.press(F), swallow([]));
    sim.release(F);
    sim.release(keys::LCONTROL);
    assert_eq!(sim.release(keys::RWIN), swallow([]));
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([kd(keys::F11), ku(keys::F11), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn modifier_releases_the_engine_never_saw_pass() {
    let mut sim = Sim::new();
    for vk in [keys::LCONTROL, keys::RSHIFT, keys::LMENU] {
        sim.hold_unseen(vk);
    }
    assert_eq!(sim.press(C), Decision::Pass);
    sim.release(C);
    for vk in [keys::LCONTROL, keys::RSHIFT, keys::LMENU] {
        assert_eq!(sim.release(vk), Decision::Pass, "{vk:#x}");
    }
    sim.assert_idle();
}

#[test]
fn capslock_without_language_switch_is_an_ordinary_key() {
    let groups = Groups {
        language_switch: false,
        ..Groups::default()
    };
    let mut sim = Sim::with(groups, LangHotkey::CtrlShift);
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(keys::CAPITAL),
        swallow([kd(keys::LCONTROL), kd(keys::CAPITAL)])
    );
    assert_eq!(sim.release(keys::CAPITAL), swallow([ku(keys::CAPITAL)]));
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn capslock_held_from_a_pause_never_meets_win() {
    let mut sim = Sim::new();
    sim.set_mode(Mode::Off);
    assert_eq!(sim.press(keys::CAPITAL), Decision::Pass);
    sim.set_mode(Mode::Active);
    sim.press(keys::LCONTROL);
    sim.press(keys::LWIN);
    sim.press(R);
    sim.release(R);
    sim.release(keys::LCONTROL);
    assert_eq!(
        sim.press(keys::CAPITAL),
        swallow([ku(keys::LWIN), kd(keys::LCONTROL), kd(keys::CAPITAL)])
    );
    assert_eq!(sim.release(keys::CAPITAL), swallow([ku(keys::CAPITAL)]));
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn altgr_tap_keeps_injected_ctrl() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(C);
    sim.release(C);
    assert_eq!(sim.altgr(true), vec![Decision::Pass, Decision::Pass]);
    assert_eq!(sim.altgr(false), vec![Decision::Pass, swallow([])]);
    assert_eq!(sim.press(V), Decision::Pass);
    assert_eq!(sim.windows(), vec![V, keys::LCONTROL]);
    sim.release(V);
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn altgr_alone_releases_its_ctrl() {
    let mut sim = Sim::new();
    sim.altgr(true);
    assert_eq!(sim.press(E), Decision::Pass);
    sim.release(E);
    assert_eq!(sim.altgr(false), vec![Decision::Pass, Decision::Pass]);
    sim.assert_idle();
}

#[test]
fn cmd_esc_does_nothing() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    assert_eq!(sim.press(keys::ESCAPE), swallow([]));
    assert_eq!(sim.release(keys::ESCAPE), swallow([]));
    sim.press(keys::LSHIFT);
    assert_eq!(
        sim.press(keys::ESCAPE),
        swallow([kd(keys::LCONTROL), kd(keys::ESCAPE)]),
        "Cmd+Shift+Esc opens Task Manager"
    );
    sim.release(keys::ESCAPE);
    sim.release(keys::LSHIFT);
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn ctrl_cmd_f11_and_g_do_nothing() {
    let mut sim = Sim::new();
    sim.press(keys::LCONTROL);
    sim.press(keys::LWIN);
    for vk in [keys::F11, letter('G')] {
        assert_eq!(sim.press(vk), swallow([]), "{vk:#x}");
        assert_eq!(sim.release(vk), swallow([]), "{vk:#x}");
    }
    sim.press(keys::LSHIFT);
    assert_eq!(sim.press(letter('G')), swallow([]));
    sim.release(letter('G'));
    sim.release(keys::LSHIFT);
    sim.release(keys::LWIN);
    sim.release(keys::LCONTROL);
    sim.assert_idle();
}

#[test]
fn cmd_tab_commits_when_cmd_comes_up_under_option() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(keys::TAB);
    sim.release(keys::TAB);
    assert_eq!(sim.press(keys::LMENU), swallow([]));
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LMENU), HOOK_OFF])
    );
    assert_eq!(sim.windows(), Vec::<u16>::new());
    assert_eq!(sim.release(keys::LMENU), swallow([]));
    sim.assert_idle();
}

#[test]
fn option_e_under_altgr_uses_the_users_altgr() {
    let mut sim = Sim::new();
    sim.press(keys::LMENU);
    sim.altgr(true);
    assert_eq!(sim.press(E), with_dummy([ku(keys::LMENU), kd(E)]));
    assert_eq!(sim.altgr(false), vec![Decision::Pass, Decision::Pass]);
    sim.release(E);
    assert_eq!(sim.release(keys::LMENU), swallow([]));
    sim.assert_idle();
}

#[test]
fn option_left_under_altgr_gives_altgr_back() {
    let mut sim = Sim::new();
    sim.altgr(true);
    sim.press(keys::LMENU);
    assert_eq!(
        sim.press(keys::LEFT),
        with_dummy([
            ku(keys::LMENU),
            ku(keys::RMENU),
            kd(keys::LCONTROL),
            kd(keys::LEFT)
        ])
    );
    sim.release(keys::LEFT);
    assert_eq!(
        sim.release(keys::LMENU),
        swallow([ku(keys::LCONTROL), kd(keys::RMENU)])
    );
    assert_eq!(sim.altgr(false), vec![Decision::Pass, Decision::Pass]);
    sim.assert_idle();
}

#[test]
fn elevated_mode_makes_cmd_do_nothing() {
    let mut sim = Sim::new();
    sim.set_mode(Mode::Elevated);
    assert_eq!(sim.press(keys::LWIN), swallow([]));
    assert_eq!(sim.press(keys::LWIN), swallow([]));
    assert_eq!(sim.press(letter('L')), swallow([]));
    assert_eq!(sim.release(letter('L')), swallow([]));
    assert_eq!(sim.press(keys::CAPITAL), swallow([]));
    assert_eq!(sim.release(keys::CAPITAL), swallow([]));
    assert_eq!(sim.press(keys::LCONTROL), Decision::Pass);
    assert_eq!(sim.press(R), swallow([]));
    sim.release(R);
    sim.release(keys::LCONTROL);
    assert_eq!(sim.release(keys::LWIN), swallow([]));
    assert_eq!(sim.windows(), Vec::<u16>::new());
    sim.assert_idle();
}

#[test]
fn elevated_mode_passes_everything_else() {
    let mut sim = Sim::new();
    sim.set_mode(Mode::Elevated);
    for vk in [
        keys::CAPITAL,
        C,
        keys::LMENU,
        E,
        keys::LCONTROL,
        keys::LSHIFT,
    ] {
        assert_eq!(sim.press(vk), Decision::Pass, "{vk:#x}");
    }
    for vk in [
        keys::CAPITAL,
        C,
        keys::LMENU,
        E,
        keys::LCONTROL,
        keys::LSHIFT,
    ] {
        assert_eq!(sim.release(vk), Decision::Pass, "{vk:#x}");
    }
    sim.press(keys::LMENU);
    assert_eq!(sim.release(keys::LMENU), Decision::Pass, "a plain Alt tap");
    sim.assert_idle();
}

#[test]
fn cmd_held_into_an_elevated_window_finishes_as_cmd() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(C);
    sim.release(C);
    assert_eq!(sim.set_mode(Mode::Elevated), vec![ku(keys::LCONTROL)]);
    assert_eq!(sim.press(V), swallow([kd(keys::LCONTROL), kd(V)]));
    sim.release(V);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn cmd_held_from_an_elevated_window_becomes_cmd_in_an_app() {
    let mut sim = Sim::new();
    sim.set_mode(Mode::Elevated);
    sim.press(keys::RWIN);
    sim.set_mode(Mode::Active);
    assert_eq!(sim.press(C), swallow([HOOK_ON, kd(keys::LCONTROL), kd(C)]));
    sim.release(C);
    assert_eq!(
        sim.release(keys::RWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn win_held_from_an_excluded_app_fires_nothing_in_an_elevated_window() {
    let mut sim = Sim::new();
    sim.set_mode(Mode::Excluded);
    assert_eq!(sim.press(keys::LWIN), Decision::Pass);
    sim.set_mode(Mode::Elevated);
    assert_eq!(sim.press(letter('L')), swallow([]));
    assert_eq!(sim.release(letter('L')), swallow([]));
    assert_eq!(sim.release(keys::LWIN), Decision::Pass);
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Key(usize, bool),
    AltGr,
    Mouse(MouseButton),
    Mode(Mode),
    App(App),
    Groups(Groups),
    Lang(LangHotkey),
    /// Lock the PC, let go of everything on the lock screen, and unlock.
    Lock,
}

const KEYS: [u16; 33] = [
    keys::LWIN,
    keys::RWIN,
    keys::LSHIFT,
    keys::RSHIFT,
    keys::LCONTROL,
    keys::RCONTROL,
    keys::LMENU,
    C,
    V,
    E,
    F,
    I,
    Q,
    letter('G'),
    letter('H'),
    letter('M'),
    keys::OEM_3,
    keys::OEM_4,
    keys::OEM_6,
    keys::SPACE,
    keys::KEY_3,
    keys::KEY_4,
    keys::KEY_5,
    keys::LEFT,
    keys::UP,
    keys::DOWN,
    keys::TAB,
    keys::BACK,
    keys::DELETE,
    keys::RETURN,
    keys::ESCAPE,
    keys::F11,
    keys::CAPITAL,
];

/// Modifiers a run can start with already down.
const START_HELD: [u16; 5] = [
    keys::LCONTROL,
    keys::RCONTROL,
    keys::LSHIFT,
    keys::RSHIFT,
    keys::LMENU,
];

fn mode() -> impl Strategy<Value = Mode> {
    prop_oneof![
        Just(Mode::Active),
        Just(Mode::Excluded),
        Just(Mode::Off),
        Just(Mode::Elevated)
    ]
}

fn app() -> impl Strategy<Value = App> {
    prop_oneof![Just(App::Other), Just(App::Explorer), Just(App::Terminal)]
}

fn button() -> impl Strategy<Value = MouseButton> {
    prop_oneof![
        Just(MouseButton::Left),
        Just(MouseButton::Right),
        Just(MouseButton::Middle)
    ]
}

fn lang() -> impl Strategy<Value = LangHotkey> {
    prop_oneof![
        Just(LangHotkey::CtrlShift),
        Just(LangHotkey::AltShift),
        Just(LangHotkey::None)
    ]
}

fn groups() -> impl Strategy<Value = Groups> {
    prop::array::uniform9(prop::bool::weighted(0.8)).prop_map(|on| Groups {
        cmd_as_ctrl: on[0],
        text_navigation: on[1],
        apps_windows: on[2],
        system: on[3],
        win_key_chord: on[4],
        typography: on[5],
        language_switch: on[6],
        finder_keys: on[7],
        terminal_copy: on[8],
    })
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        40 => (0..KEYS.len(), prop::bool::weighted(0.25))
            .prop_map(|(key, repeat)| Step::Key(key, repeat)),
        2 => Just(Step::AltGr),
        3 => button().prop_map(Step::Mouse),
        2 => mode().prop_map(Step::Mode),
        1 => app().prop_map(Step::App),
        1 => groups().prop_map(Step::Groups),
        1 => lang().prop_map(Step::Lang),
        1 => Just(Step::Lock),
    ]
}

/// With no Cmd, Option, or other key held, Windows sees exactly the Ctrl and Shift keys held.
/// Keys held since before the engine started are left out: it can't know about them.
fn assert_settled(sim: &Sim) {
    let modifiers = [keys::LSHIFT, keys::RSHIFT, keys::LCONTROL, keys::RCONTROL];
    let busy = sim
        .physical
        .iter()
        .any(|vk| !modifiers.contains(vk) && !sim.unseen.contains(vk));
    if !busy {
        let windows: BTreeSet<u16> = sim.windows.difference(&sim.unseen).copied().collect();
        let physical: BTreeSet<u16> = sim.physical.difference(&sim.unseen).copied().collect();
        assert_eq!(windows, physical);
    }
}

fn lock(sim: &mut Sim, buttons: &mut BTreeSet<u8>) {
    let held: Vec<u16> = sim.physical.iter().copied().collect();
    for vk in held {
        sim.release_unseen(vk);
        if vk == keys::RMENU {
            sim.windows.remove(&keys::LCONTROL);
        }
    }
    for id in std::mem::take(buttons) {
        sim.mouse.remove(&id);
    }
    sim.reset();
    assert!(
        sim.windows.is_empty(),
        "after unlock Windows sees {:x?}",
        sim.windows
    );
    assert!(!sim.hook);
}

fn mouse_button(id: u8) -> MouseButton {
    [MouseButton::Left, MouseButton::Right, MouseButton::Middle][usize::from(id)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn any_sequence_leaves_nothing_stuck(
        start in prop::collection::btree_set(0..START_HELD.len(), 0..3),
        steps in prop::collection::vec(step(), 0..80),
        lang in lang(),
        groups in groups(),
    ) {
        let mut sim = Sim::with(groups, lang);
        let mut buttons = BTreeSet::new();
        for index in start {
            sim.hold_unseen(START_HELD[index]);
        }
        for step in steps {
            match step {
                Step::Key(index, repeat) => {
                    let vk = KEYS[index];
                    if sim.physical.contains(&vk) && !repeat {
                        sim.release(vk);
                    } else {
                        sim.press(vk);
                    }
                }
                Step::AltGr => {
                    let held = sim.physical.contains(&keys::RMENU);
                    sim.altgr(!held);
                }
                Step::Mouse(button) => {
                    let id = button as u8;
                    let down = buttons.insert(id);
                    if !down {
                        buttons.remove(&id);
                    }
                    sim.mouse(button, down);
                }
                Step::Mode(mode) => {
                    sim.set_mode(mode);
                }
                Step::App(app) => sim.ctx.app = app,
                Step::Groups(groups) => sim.set_groups(groups),
                Step::Lang(lang) => sim.engine.set_lang_hotkey(lang),
                Step::Lock => lock(&mut sim, &mut buttons),
            }
            prop_assert!(sim.engine.cmd_held() || !sim.hook, "mouse hook on without Cmd");
            assert_settled(&sim);
        }
        for id in std::mem::take(&mut buttons) {
            sim.mouse(mouse_button(id), false);
        }
        if sim.physical.contains(&keys::RMENU) {
            sim.altgr(false);
        }
        let held: Vec<u16> = sim.physical.iter().copied().collect();
        for vk in held {
            sim.release(vk);
            assert_settled(&sim);
        }
        sim.assert_idle();
    }
}

#[test]
fn alt_left_down_for_an_elevated_window_goes_on_return() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    assert_eq!(sim.press(Q), swallow([kd(keys::LMENU), kd(keys::F4)]));
    // Alt+F4 closed the app, and an elevated window took focus.
    assert_eq!(
        sim.enter_elevated(),
        [ku(keys::LMENU)],
        "sent, but Windows drops it"
    );
    sim.blind(Q, false);
    sim.blind(keys::LWIN, false);
    assert_eq!(sim.windows(), vec![keys::F4, keys::LMENU]);
    assert_eq!(
        sim.leave_elevated(Mode::Active),
        [
            ku(keys::F4),
            kd(keys::DUMMY),
            ku(keys::DUMMY),
            ku(keys::LMENU),
            HOOK_OFF
        ]
    );
    sim.assert_idle();
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(C),
        swallow([kd(keys::LCONTROL), kd(C)]),
        "Cmd works again"
    );
    sim.release(C);
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn a_modifier_released_in_an_elevated_window_is_forgotten() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(keys::LSHIFT), Decision::Pass);
    sim.enter_elevated();
    sim.blind(keys::LSHIFT, false);
    assert_eq!(sim.leave_elevated(Mode::Active), Vec::<Output>::new());
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(letter('Z')),
        swallow([kd(keys::LCONTROL), kd(letter('Z'))]),
        "undo, not redo"
    );
    sim.release(letter('Z'));
    sim.release(keys::LWIN);
    assert_eq!(sim.press(keys::LSHIFT), Decision::Pass, "not a repeat");
    sim.release(keys::LSHIFT);
    sim.assert_idle();
}

#[test]
fn a_modifier_pressed_in_an_elevated_window_is_adopted() {
    let mut sim = Sim::new();
    sim.enter_elevated();
    sim.blind(keys::LCONTROL, true);
    assert_eq!(sim.leave_elevated(Mode::Active), Vec::<Output>::new());
    assert_eq!(sim.press(C), Decision::Pass, "Ctrl+C as typed");
    sim.release(C);
    assert_eq!(sim.release(keys::LCONTROL), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn cmd_pressed_in_an_elevated_window_becomes_cmd_again() {
    let mut sim = Sim::new();
    sim.enter_elevated();
    sim.blind(keys::LWIN, true);
    assert_eq!(sim.leave_elevated(Mode::Active), Vec::<Output>::new());
    let decision = sim.press(letter('L'));
    let Decision::Swallow(outputs) = decision else {
        panic!("Cmd+L reached Windows as Win+L");
    };
    assert!(outputs.contains(&ku(keys::LWIN)), "{outputs:?}");
    sim.release(letter('L'));
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn cmd_held_through_an_elevated_window_stays_cmd() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.enter_elevated();
    assert_eq!(sim.leave_elevated(Mode::Active), Vec::<Output>::new());
    assert!(sim.engine.cmd_held());
    assert_eq!(sim.press(C), swallow([kd(keys::LCONTROL), kd(C)]));
    sim.release(C);
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn resync_never_trusts_a_key_only_raw_input_saw() {
    let mut engine = Engine::new(Groups::default(), LangHotkey::CtrlShift);
    assert_eq!(
        engine.resync(rekey_core::ModKeys::LCTRL, false, |_| false),
        Vec::<Output>::new()
    );
    let ctx = Context::default();
    let v = KeyEvent {
        vk: V,
        scan: 0,
        down: true,
    };
    assert_eq!(engine.on_key(v, &ctx), Decision::Pass, "no phantom Ctrl");
}

/// A program that releases a held modifier around its own keys and presses it back, as
/// `AutoHotkey`'s `Send` does.
#[test]
fn a_modifier_another_program_presses_back_comes_up_with_the_user() {
    for vk in [keys::LSHIFT, keys::RSHIFT, keys::LCONTROL, keys::RCONTROL] {
        let mut sim = Sim::new();
        assert_eq!(sim.press(vk), Decision::Pass);
        sim.other(vk, false);
        sim.other(letter('X'), true);
        sim.other(letter('X'), false);
        sim.other(vk, true);
        assert_eq!(sim.release(vk), Decision::Pass, "{vk:#x}");
        sim.assert_idle();
    }
}

#[test]
fn ctrl_another_program_presses_back_mid_cmd_comes_up_with_cmd() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(C);
    sim.release(C);
    sim.other(keys::LCONTROL, false);
    sim.other(letter('X'), true);
    sim.other(letter('X'), false);
    sim.other(keys::LCONTROL, true);
    assert_eq!(sim.press(V), Decision::Pass, "Ctrl is down again");
    sim.release(V);
    assert_eq!(
        sim.release(keys::LWIN),
        swallow([ku(keys::LCONTROL), HOOK_OFF])
    );
    sim.assert_idle();
}

#[test]
fn a_program_pressing_its_own_modifier_changes_nothing() {
    let mut sim = Sim::new();
    sim.other(keys::LSHIFT, true);
    sim.other(letter('A'), true);
    sim.other(letter('A'), false);
    sim.other(keys::LSHIFT, false);
    assert_eq!(sim.press(C), Decision::Pass);
    sim.release(C);
    sim.assert_idle();
}

#[test]
fn a_right_shift_another_program_took_comes_back_as_itself() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(keys::RSHIFT), Decision::Pass);
    sim.other(keys::RSHIFT, true);
    sim.other(keys::RSHIFT, false);
    assert_eq!(sim.press(C), swallow([kd(keys::RSHIFT), kd(C)]));
    assert_eq!(sim.release(C), swallow([ku(C)]));
    assert_eq!(sim.release(keys::RSHIFT), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn a_right_ctrl_another_program_took_comes_back_as_itself() {
    let mut sim = Sim::new();
    sim.press(keys::RCONTROL);
    sim.other(keys::RCONTROL, false);
    assert_eq!(sim.press(C), swallow([kd(keys::RCONTROL), kd(C)]));
    sim.release(C);
    assert_eq!(sim.release(keys::RCONTROL), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn right_ctrl_from_a_ctrl_cmd_chord_comes_up_after_an_elevated_window() {
    let mut sim = Sim::new();
    sim.press(keys::RCONTROL);
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(R),
        swallow([ku(keys::RCONTROL), kd(keys::LWIN), kd(R)])
    );
    sim.release(R);
    sim.enter_elevated();
    sim.blind(keys::LWIN, false);
    sim.leave_elevated(Mode::Active);
    assert_eq!(sim.press(C), swallow([kd(keys::RCONTROL), kd(C)]));
    sim.release(C);
    assert_eq!(sim.release(keys::RCONTROL), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn altgr_held_while_leaving_an_elevated_window_keeps_its_ctrl() {
    let mut sim = Sim::new();
    sim.enter_elevated();
    // Windows holds AltGr's made-up left Ctrl, which raw input never reports.
    sim.blind(keys::LCONTROL, true);
    sim.physical.remove(&keys::LCONTROL);
    sim.blind(keys::RMENU, true);
    assert_eq!(sim.leave_elevated(Mode::Active), Vec::<Output>::new());
    assert_eq!(sim.altgr(false), vec![Decision::Pass, Decision::Pass]);
    sim.assert_idle();
}

#[test]
fn right_alt_without_altgr_lets_go_of_rekeys_ctrl_after_an_elevated_window() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(C);
    sim.release(C);
    sim.enter_elevated();
    sim.blind(keys::LWIN, false);
    // On a layout without AltGr, right Alt comes with no made-up Ctrl.
    sim.blind(keys::RMENU, true);
    assert_eq!(
        sim.leave_elevated(Mode::Active),
        [ku(keys::LCONTROL), HOOK_OFF]
    );
    sim.release(keys::RMENU);
    sim.assert_idle();
}

/// A reset, such as after a keyboard reconnects, sends its releases into the admin window,
/// where Windows drops them, so Rekey's left Ctrl can still be down there.
#[test]
fn a_reset_in_an_elevated_window_still_lets_go_of_rekeys_ctrl_on_return() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(C);
    sim.release(C);
    sim.enter_elevated();
    sim.reset_in_elevated();
    assert_eq!(sim.windows(), vec![keys::LCONTROL]);
    sim.blind(keys::LWIN, false);
    sim.blind(keys::RMENU, true);
    assert_eq!(sim.leave_elevated(Mode::Active), [ku(keys::LCONTROL)]);
    sim.release(keys::RMENU);
    sim.assert_idle();
}

#[test]
fn a_reset_in_an_elevated_window_still_lets_go_of_a_mapped_key_on_return() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    assert_eq!(sim.press(keys::LEFT), swallow([kd(keys::HOME)]));
    sim.enter_elevated();
    sim.reset_in_elevated();
    sim.blind(keys::LEFT, false);
    sim.blind(keys::LWIN, false);
    assert_eq!(sim.leave_elevated(Mode::Active), [ku(keys::HOME)]);
    sim.assert_idle();
}

/// The reset forgets the left Cmd. Its release passes, and Windows lets go of the Windows
/// key Rekey holds for Win+R with it.
#[test]
fn a_cmd_release_the_engine_forgot_lets_go_of_rekeys_windows_key() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.enter_elevated();
    sim.reset_in_elevated();
    sim.leave_elevated(Mode::Active);
    sim.press(keys::LCONTROL);
    sim.press(keys::RWIN);
    assert_eq!(
        sim.press(R),
        swallow([ku(keys::LCONTROL), kd(keys::LWIN), kd(R)])
    );
    assert_eq!(sim.release(keys::LWIN), Decision::Pass);
    sim.release(R);
    assert_eq!(
        sim.release(keys::RWIN),
        swallow([kd(keys::LCONTROL), HOOK_OFF])
    );
    sim.release(keys::LCONTROL);
    sim.assert_idle();
}

#[test]
fn right_alt_after_option_left_in_an_elevated_window_leaves_no_ctrl() {
    let mut sim = Sim::new();
    sim.press(keys::LMENU);
    sim.press(keys::LEFT);
    assert_eq!(sim.windows(), vec![keys::LEFT, keys::LCONTROL]);
    sim.enter_elevated();
    sim.blind(keys::RMENU, true);
    sim.leave_elevated(Mode::Active);
    sim.release(keys::LEFT);
    sim.release(keys::LMENU);
    sim.release(keys::RMENU);
    sim.assert_idle();
}

/// On an `AltGr` layout Rekey can't tell its own left Ctrl from `AltGr`'s, so it lets go of
/// both. `AltGr` then types as right Alt until it comes up, and nothing stays down.
#[test]
fn altgr_after_rekeys_ctrl_went_into_an_elevated_window_lets_go_of_that_ctrl() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(C);
    sim.release(C);
    sim.enter_elevated();
    sim.blind(keys::LWIN, false);
    sim.blind(keys::LCONTROL, true);
    sim.physical.remove(&keys::LCONTROL);
    sim.blind(keys::RMENU, true);
    assert_eq!(
        sim.leave_elevated(Mode::Active),
        [ku(keys::LCONTROL), HOOK_OFF]
    );
    assert_eq!(sim.altgr(false), vec![Decision::Pass, Decision::Pass]);
    sim.assert_idle();
}

#[test]
fn a_shift_a_program_holds_after_the_user_let_go_stays_the_programs() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(keys::LSHIFT), Decision::Pass);
    sim.other(keys::LSHIFT, false);
    assert_eq!(sim.release(keys::LSHIFT), swallow([]));
    // An on-screen keyboard holds Shift.
    sim.other(keys::LSHIFT, true);
    assert_eq!(
        sim.press(C),
        Decision::Pass,
        "Shift+C, as the program wants"
    );
    sim.release(C);
    sim.other(keys::LSHIFT, false);
    sim.assert_idle();
}

#[test]
fn a_ctrl_a_program_holds_after_cmd_came_up_stays_the_programs() {
    let mut sim = Sim::new();
    sim.press(keys::LWIN);
    sim.press(C);
    sim.release(C);
    sim.other(keys::LCONTROL, false);
    assert_eq!(sim.release(keys::LWIN), swallow([HOOK_OFF]));
    sim.other(keys::LCONTROL, true);
    assert_eq!(sim.press(C), Decision::Pass, "Ctrl+C, as the program wants");
    sim.release(C);
    sim.other(keys::LCONTROL, false);
    sim.assert_idle();
}

#[test]
fn right_shift_coming_up_leaves_a_left_shift_held_through_an_elevated_window() {
    let mut sim = Sim::new();
    sim.loose_releases = true;
    sim.press(keys::RSHIFT);
    sim.enter_elevated();
    sim.windows.remove(&keys::RSHIFT);
    sim.blind(keys::LSHIFT, true);
    sim.windows.remove(&keys::LSHIFT);
    sim.leave_elevated(Mode::Active);
    assert_eq!(sim.press(C), swallow([kd(keys::RSHIFT), kd(C)]));
    sim.release(C);
    assert_eq!(sim.release(keys::RSHIFT), Decision::Pass);
    sim.release(keys::LSHIFT);
    sim.assert_idle();
}

#[test]
fn caps_lock_pressed_again_in_an_elevated_window_comes_up() {
    let mut sim = Sim::new();
    assert_ne!(sim.press(keys::CAPITAL), Decision::Pass);
    sim.enter_elevated();
    sim.blind(keys::CAPITAL, false);
    sim.blind(keys::CAPITAL, true);
    sim.leave_elevated(Mode::Active);
    assert_eq!(sim.release(keys::CAPITAL), Decision::Pass);
    sim.assert_idle();
}

#[test]
fn a_key_held_from_an_elevated_window_comes_up_when_its_repeat_changes_meaning() {
    let mut sim = Sim::new();
    sim.enter_elevated();
    sim.blind(Q, true);
    sim.leave_elevated(Mode::Active);
    sim.press(keys::LWIN);
    assert_eq!(
        sim.press(Q),
        swallow([ku(Q), kd(keys::LMENU), kd(keys::F4)])
    );
    assert_eq!(sim.release(Q), swallow([ku(keys::F4)]));
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn a_key_another_program_releases_is_forgotten() {
    let mut sim = Sim::new();
    assert_eq!(sim.press(Q), Decision::Pass);
    sim.other(Q, false);
    assert_eq!(sim.press(keys::LWIN), swallow([HOOK_ON]));
    assert_eq!(sim.release(Q), Decision::Pass);
    sim.release(keys::LWIN);
    sim.assert_idle();
}

#[test]
fn a_wheel_turn_an_x_button_or_another_programs_click_opens_no_start() {
    let mut sim = Sim::new();
    sim.press(keys::LCONTROL);
    sim.press(keys::LWIN);
    sim.engine.on_other_input();
    assert_eq!(sim.release(keys::LWIN), swallow([HOOK_OFF]));
    sim.release(keys::LCONTROL);
    assert_eq!(sim.start_taps, 0);
    sim.assert_idle();
}

#[derive(Clone, Copy, Debug)]
enum Mixed {
    Key(usize, bool),
    /// The user's right Alt, which is `AltGr` on some layouts.
    RightAlt,
    /// Another program presses or releases a key, whether or not anyone holds it.
    Other(usize, bool),
    Mouse(MouseButton),
    Mode(Mode),
    /// Focus moves into an elevated window, or out of one. Going in, `true` means Windows
    /// takes the releases Rekey sends on the way after all.
    Elevate(bool),
    /// A reset while an elevated window has focus, as when a keyboard reconnects.
    Reset,
    Groups(Groups),
    Lock,
}

fn mixed() -> impl Strategy<Value = Mixed> {
    prop_oneof![
        40 => (0..KEYS.len(), prop::bool::weighted(0.25)).prop_map(|(key, repeat)| Mixed::Key(key, repeat)),
        3 => Just(Mixed::RightAlt),
        12 => (0..=KEYS.len(), any::<bool>()).prop_map(|(key, down)| Mixed::Other(key, down)),
        3 => button().prop_map(Mixed::Mouse),
        2 => mode().prop_filter("not elevated", |mode| *mode != Mode::Elevated).prop_map(Mixed::Mode),
        3 => any::<bool>().prop_map(Mixed::Elevate),
        1 => Just(Mixed::Reset),
        1 => groups().prop_map(Mixed::Groups),
        1 => Just(Mixed::Lock),
    ]
}

/// Indexes into [`KEYS`] for the left Cmd, the Ctrl and Shift keys, a Cmd target, an Option
/// target, and Caps Lock.
const FOCUSED_KEYS: [usize; 8] = [0, 2, 3, 4, 5, 7, 23, 32];
/// Indexes into [`KEYS`] for other programs' Ctrl and Shift keys.
const FOCUSED_OTHER: [usize; 4] = [2, 3, 4, 5];

/// Mostly Ctrl and Shift, from the user and from other programs, pauses, and elevated windows,
/// where held keys go wrong.
fn focused() -> impl Strategy<Value = Mixed> {
    prop_oneof![
        30 => (prop::sample::select(FOCUSED_KEYS.to_vec()), prop::bool::weighted(0.1))
            .prop_map(|(key, repeat)| Mixed::Key(key, repeat)),
        2 => Just(Mixed::RightAlt),
        20 => (prop::sample::select(FOCUSED_OTHER.to_vec()), any::<bool>())
            .prop_map(|(key, down)| Mixed::Other(key, down)),
        4 => mode().prop_filter("not elevated", |mode| *mode != Mode::Elevated).prop_map(Mixed::Mode),
        4 => any::<bool>().prop_map(Mixed::Elevate),
        1 => Just(Mixed::Reset),
    ]
}

/// Indexes into [`KEYS`] for the left Cmd, the Ctrl and Shift keys, and two Cmd targets.
const PROGRAMS_KEYS: [usize; 7] = [0, 2, 3, 4, 5, 7, 23];

/// The user's and other programs' Ctrl and Shift keys, Cmd, and pauses, with no elevated
/// window.
fn programs() -> impl Strategy<Value = Mixed> {
    prop_oneof![
        20 => (prop::sample::select(PROGRAMS_KEYS.to_vec()), prop::bool::weighted(0.1))
            .prop_map(|(key, repeat)| Mixed::Key(key, repeat)),
        20 => (prop::sample::select(FOCUSED_OTHER.to_vec()), any::<bool>())
            .prop_map(|(key, down)| Mixed::Other(key, down)),
        4 => mode().prop_filter("not elevated", |mode| *mode != Mode::Elevated).prop_map(Mixed::Mode),
    ]
}

/// What [`play_mixed`] tracks beside the simulator.
#[derive(Default)]
struct World {
    buttons: BTreeSet<u8>,
    /// Keys another program has down.
    foreign: BTreeSet<u16>,
    elevated: bool,
    /// Whether right Alt is `AltGr`, which Windows wraps in a made-up left Ctrl.
    altgr: bool,
    /// Ctrl and Shift keys the user held through an elevated window while Windows let go of
    /// them there, until the user lets go.
    lost: BTreeSet<u16>,
    /// The lost keys the engine doesn't know are held: pressed in an elevated window, or held
    /// through a reset there. Rekey can't tell those from keys left over from before a reset,
    /// so it counts them as up.
    unknown: BTreeSet<u16>,
    /// Ctrl and Shift keys pressed in the current elevated stretch, or held at a reset there.
    blind: BTreeSet<u16>,
    /// Unknown keys Rekey pressed while the user held the other key of the pair.
    misplaced: BTreeSet<u16>,
    /// Ctrl and Shift keys another program released while the user held them.
    taken: BTreeSet<u16>,
    /// Other programs' keys that may come up with no release from the program: the user let
    /// go of the same key, Windows' made-up `AltGr` Ctrl came up, focus left an elevated
    /// window, or the key went down during a Cmd layer or an Option hold, whose end lets go
    /// of it by design.
    excused: BTreeSet<u16>,
}

const CTRL_SHIFT: [u16; 4] = [keys::LSHIFT, keys::RSHIFT, keys::LCONTROL, keys::RCONTROL];

/// Keys that may be held at a quiet point, where Windows should hold exactly what the user and
/// other programs hold.
const QUIET: [u16; 5] = [
    keys::LSHIFT,
    keys::RSHIFT,
    keys::LCONTROL,
    keys::RCONTROL,
    keys::RMENU,
];

/// The key another program sends for `index`: one of [`KEYS`], or right Alt past the end.
/// Windows keys are left out, since another program's never becomes Cmd. So is right Alt on
/// an `AltGr` layout, where Windows would add a made-up Ctrl the simulator doesn't model.
fn other_key(index: usize, world: &World) -> Option<u16> {
    let vk = KEYS.get(index).copied().unwrap_or(keys::RMENU);
    let win = ModKeys::from_vk(vk).is_some_and(|key| key.intersects(ModKeys::WIN));
    let altgr = vk == keys::RMENU && world.altgr;
    (!win && !altgr).then_some(vk)
}

/// The other key of a Ctrl or Shift pair.
fn other_side(vk: u16) -> u16 {
    match vk {
        keys::LSHIFT => keys::RSHIFT,
        keys::RSHIFT => keys::LSHIFT,
        keys::LCONTROL => keys::RCONTROL,
        _ => keys::LCONTROL,
    }
}

/// Whether Rekey may let go of `key` although the user holds it. Rekey doesn't know the key
/// is held, so when a target needs that kind it presses the key itself and lets go of it
/// after. With the other key of the pair held and known, it presses that one instead.
fn may_let_go(world: &World, key: u16) -> bool {
    world.unknown.contains(&key) && !world.misplaced.contains(&key)
}

/// Notes the unknown keys Windows holds again because Rekey pressed them in place of the
/// other key of the pair, which the user holds and the engine knows about.
fn note_misplaced(sim: &Sim, world: &mut World) {
    let unknown = world.unknown.clone();
    world.misplaced.retain(|key| unknown.contains(key));
    for key in unknown {
        let other = other_side(key);
        if !sim.windows.contains(&key) {
            world.misplaced.remove(&key);
        } else if sim.rekey_downs.contains(&key)
            && sim.physical.contains(&other)
            && !world.unknown.contains(&other)
        {
            world.misplaced.insert(key);
        }
    }
}

/// The user's right Alt going down or up in an elevated window.
fn blind_right_alt(sim: &mut Sim, down: bool, altgr: bool) {
    sim.blind(keys::RMENU, down);
    if altgr && down {
        sim.windows.insert(keys::LCONTROL);
    } else if altgr {
        sim.windows.remove(&keys::LCONTROL);
    }
}

/// Plays one step of a mixed sequence. It checks that a key the user lets go of never takes
/// another modifier the user holds with it, then runs [`check_quiet`].
fn play_mixed(sim: &mut Sim, step: Mixed, world: &mut World) -> Result<(), TestCaseError> {
    let layer = |sim: &Sim| sim.engine.cmd_held() || sim.physical.contains(&keys::LMENU);
    sim.rekey_downs.clear();
    if layer(sim) {
        world.excused.extend(world.foreign.iter().copied());
    }
    match step {
        Mixed::Key(index, repeat) => play_key(sim, world, KEYS[index], repeat)?,
        Mixed::RightAlt => {
            let down = !sim.physical.contains(&keys::RMENU);
            if !down && world.foreign.contains(&keys::RMENU) {
                world.excused.insert(keys::RMENU);
            }
            if !down && world.altgr {
                world.excused.insert(keys::LCONTROL);
                if sim.physical.contains(&keys::LCONTROL) {
                    // Windows' made-up Ctrl release lets go of the user's left Ctrl too.
                    world.taken.insert(keys::LCONTROL);
                }
            }
            if world.elevated {
                blind_right_alt(sim, down, world.altgr);
            } else if world.altgr {
                sim.altgr(down);
            } else if down {
                sim.press(keys::RMENU);
            } else {
                sim.release(keys::RMENU);
            }
        }
        Mixed::Other(index, down) => {
            let layer = layer(sim);
            play_other(sim, world, index, down, layer);
        }
        Mixed::Mouse(button) if !world.elevated => {
            let id = button as u8;
            let down = world.buttons.insert(id);
            if !down {
                world.buttons.remove(&id);
            }
            sim.mouse(button, down);
        }
        Mixed::Mode(mode) if !world.elevated => {
            sim.set_mode(mode);
        }
        Mixed::Elevate(applied) => {
            if world.elevated {
                leave(sim, world);
            } else if applied {
                let outputs = sim.enter_elevated();
                sim.apply(&outputs, false);
            } else {
                sim.enter_elevated();
            }
            world.elevated = !world.elevated;
        }
        Mixed::Reset if world.elevated => {
            sim.reset_in_elevated();
            let held = sim.physical.iter().filter(|key| CTRL_SHIFT.contains(key));
            world.blind.extend(held);
        }
        Mixed::Groups(groups) => sim.set_groups(groups),
        Mixed::Lock if !world.elevated => {
            for vk in std::mem::take(&mut world.foreign) {
                sim.other(vk, false);
            }
            lock(sim, &mut world.buttons);
            world.lost.clear();
            world.unknown.clear();
            world.misplaced.clear();
            world.taken.clear();
            world.excused.clear();
        }
        Mixed::Mouse(_) | Mixed::Mode(_) | Mixed::Reset | Mixed::Lock => {}
    }
    if layer(sim) {
        world.excused.extend(world.foreign.iter().copied());
    }
    if !world.elevated {
        note_misplaced(sim, world);
    }
    check_quiet(sim, world)
}

/// The user's key `vk` going down or up, or repeating.
fn play_key(sim: &mut Sim, world: &mut World, vk: u16, repeat: bool) -> Result<(), TestCaseError> {
    let down = repeat || !sim.physical.contains(&vk);
    if !(repeat && sim.physical.contains(&vk)) {
        world.taken.remove(&vk);
    }
    if !down && world.foreign.contains(&vk) {
        world.excused.insert(vk);
    }
    if world.elevated {
        if down && CTRL_SHIFT.contains(&vk) {
            world.blind.insert(vk);
        }
        sim.blind(vk, down);
    } else if down {
        sim.press(vk);
        if sim.windows.contains(&vk) {
            world.lost.remove(&vk);
            world.unknown.remove(&vk);
        }
    } else {
        world.lost.remove(&vk);
        world.unknown.remove(&vk);
        let kept: Vec<u16> = CTRL_SHIFT
            .into_iter()
            .filter(|key| {
                *key != vk
                    && sim.physical.contains(key)
                    && sim.windows.contains(key)
                    && !may_let_go(world, *key)
            })
            .collect();
        sim.release(vk);
        for key in kept {
            prop_assert!(
                sim.windows.contains(&key),
                "letting go of {vk:#x} let go of {key:#x}, which the user holds"
            );
        }
    }
    Ok(())
}

/// Another program's key for `index` going down or up. `layer` says whether a Cmd layer or an
/// Option hold is up.
fn play_other(sim: &mut Sim, world: &mut World, index: usize, down: bool, layer: bool) {
    let Some(vk) = other_key(index, world) else {
        return;
    };
    if down {
        world.foreign.insert(vk);
        world.excused.remove(&vk);
        world.taken.remove(&vk);
        if layer {
            world.excused.insert(vk);
        }
    } else {
        world.foreign.remove(&vk);
        if sim.physical.contains(&vk) && sim.windows.contains(&vk) {
            world.taken.insert(vk);
        }
    }
    if !world.elevated {
        sim.other(vk, down);
    } else if down {
        sim.windows.insert(vk);
    } else {
        sim.windows.remove(&vk);
    }
}

/// Focus leaves the elevated window. The resync lets go of every key Windows holds that the
/// user doesn't, other programs' keys included.
fn leave(sim: &mut Sim, world: &mut World) {
    for key in CTRL_SHIFT {
        if !sim.physical.contains(&key) {
            continue;
        }
        if sim.windows.contains(&key) {
            world.unknown.remove(&key);
        } else {
            world.lost.insert(key);
            if world.blind.contains(&key) {
                world.unknown.insert(key);
            }
        }
    }
    world.blind.clear();
    world.excused.extend(world.foreign.iter().copied());
    sim.leave_elevated(Mode::Active);
}

/// With nothing but Ctrl, Shift, or right Alt held, outside an elevated window, Windows holds
/// no key that neither the user nor another program holds. It holds each Ctrl and Shift the
/// user does, unless another program or an elevated window let go of it, and it still holds
/// each key another program pressed.
fn check_quiet(sim: &Sim, world: &World) -> Result<(), TestCaseError> {
    if world.elevated || !sim.physical.iter().all(|key| QUIET.contains(key)) {
        return Ok(());
    }
    let mut allowed: BTreeSet<u16> = sim.physical.union(&world.foreign).copied().collect();
    if world.altgr && sim.physical.contains(&keys::RMENU) {
        allowed.insert(keys::LCONTROL);
    }
    let stuck: Vec<u16> = sim.windows.difference(&allowed).copied().collect();
    prop_assert!(
        stuck.is_empty(),
        "stuck: Windows holds {stuck:x?} with only {:x?} held, other programs {:x?}",
        sim.physical,
        world.foreign
    );
    if sim.ctx.mode == Mode::Active {
        for key in CTRL_SHIFT {
            prop_assert!(
                !sim.physical.contains(&key)
                    || sim.windows.contains(&key)
                    || world.taken.contains(&key)
                    || world.lost.contains(&key),
                "the user holds {key:#x} but Windows doesn't: Windows holds {:x?}",
                sim.windows
            );
        }
    }
    for key in &world.foreign {
        prop_assert!(
            sim.windows.contains(key) || sim.physical.contains(key) || world.excused.contains(key),
            "Rekey let go of another program's {key:#x}: Windows holds {:x?}",
            sim.windows
        );
    }
    Ok(())
}

/// Plays `steps`, then lets go of everything and checks that Windows holds nothing.
fn play_all(steps: Vec<Mixed>, groups: Groups, altgr: bool) -> Result<(), TestCaseError> {
    let mut sim = Sim::with(groups, LangHotkey::CtrlShift);
    sim.win_shortcuts_allowed = true;
    sim.loose_releases = true;
    let mut world = World {
        altgr,
        ..World::default()
    };
    for step in steps {
        play_mixed(&mut sim, step, &mut world)?;
    }
    if world.elevated {
        sim.leave_elevated(Mode::Active);
    }
    for id in std::mem::take(&mut world.buttons) {
        sim.mouse(mouse_button(id), false);
    }
    for vk in std::mem::take(&mut world.foreign) {
        sim.other(vk, false);
    }
    if altgr && sim.physical.contains(&keys::RMENU) {
        sim.altgr(false);
    }
    let held: Vec<u16> = sim.physical.iter().copied().collect();
    for vk in held {
        sim.release(vk);
    }
    prop_assert!(
        sim.windows.is_empty(),
        "Windows still sees {:x?}",
        sim.windows
    );
    prop_assert!(!sim.hook, "the mouse hook is still on");
    prop_assert!(!sim.engine.cmd_held());
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    /// Other programs' keys, pressed and released in any order, and elevated windows between
    /// typed keys. Every quiet point passes [`check_quiet`], and once every key, button, and
    /// other program's key is up, Windows holds nothing.
    #[test]
    fn other_programs_and_elevated_windows_leave_nothing_stuck(
        steps in prop::collection::vec(mixed(), 0..80),
        groups in groups(),
        altgr in any::<bool>(),
    ) {
        play_all(steps, groups, altgr)?;
    }

    /// The same with mostly modifiers, other programs' modifiers, and elevated windows.
    #[test]
    fn held_modifiers_through_other_programs_and_elevated_windows_stay_right(
        steps in prop::collection::vec(focused(), 0..40),
        groups in groups(),
        altgr in any::<bool>(),
    ) {
        play_all(steps, groups, altgr)?;
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8000))]

    /// The user's and other programs' Ctrl and Shift keys, Cmd, and pauses: every quiet
    /// point passes [`check_quiet`], and nothing stays down at the end.
    #[test]
    fn other_programs_modifiers_stay_down_until_they_let_go(
        steps in prop::collection::vec(programs(), 0..30),
        groups in groups(),
    ) {
        play_all(steps, groups, false)?;
    }
}
