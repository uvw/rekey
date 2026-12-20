//! Scenario tests for the key engine. A simulator feeds physical events, applies each decision
//! to a model of the keys Windows believes are down, and checks for lone Alt or Win taps.

use proptest::prelude::*;
use rekey_core::keys::{self, letter};
use rekey_core::{
    App, Command, Context, Decision, Engine, Groups, KeyEvent, LangHotkey, Mode, MouseButton,
    Output,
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
    /// Shell shortcuts that reached Windows in Active mode without the user asking for them.
    shortcuts: Vec<String>,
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
            shortcuts: Vec::new(),
        }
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
        match &decision {
            Decision::Pass => self.windows_key(event.vk, event.down, lenient),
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

    /// A key released on the secure desktop, where the hook doesn't run.
    fn release_unseen(&mut self, vk: u16) {
        self.physical.remove(&vk);
        self.windows.remove(&vk);
        self.unseen.remove(&vk);
    }

    fn reset(&mut self) -> Vec<Output> {
        let outputs = self.engine.reset();
        self.apply(&outputs, true);
        outputs
    }

    fn apply(&mut self, outputs: &[Output], lenient: bool) {
        for output in outputs {
            match *output {
                // Two held keys can map to one target, so an injected key may already be up.
                Output::Key { vk, down } => {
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
        } else if win && !user_ctrl && !documented_win.contains(&vk) {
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
fn game_mode_passes_cmd_and_option_but_switches_language() {
    let mut sim = Sim::new();
    sim.set_mode(Mode::Game);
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
        "a game sees a plain Alt tap"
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
        swallow([kd(keys::LCONTROL), kd(keys::LEFT)])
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
    assert_eq!(sim.press(C), swallow([]));
    assert_eq!(sim.release(C), swallow([]));
    assert_eq!(sim.mouse(MouseButton::Left, true), Decision::Pass);
    sim.mouse(MouseButton::Left, false);
    assert_eq!(sim.release(keys::LWIN), swallow([]));
    sim.press(keys::LMENU);
    assert_eq!(sim.press(E), Decision::Pass);
    sim.release(E);
    sim.release(keys::LMENU);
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
    sim.set_mode(Mode::Game);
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
    sim.set_mode(Mode::Game);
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
fn win_held_from_a_game_fires_nothing_in_an_elevated_window() {
    let mut sim = Sim::new();
    sim.set_mode(Mode::Game);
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
        Just(Mode::Game),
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
                Step::Groups(groups) => sim.engine.set_groups(groups),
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
