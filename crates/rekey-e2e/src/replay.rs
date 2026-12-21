//! Plays a case through `rekey-core`'s engine alone, with no hooks or windows.
//!
//! A live run replays every case first and refuses one that could open Game Bar (Win+G) or
//! the Xbox full screen experience (Win+F11). Those listeners read raw input, which the
//! harness's hook can't hide, so they see the harness's own presses as well as Rekey's.

use crate::cases::{Phase, Resolved};
use crate::lang::LangHotkey;
use crate::notation::{Event, Input, Origin, Step};
use rekey_core::engine::{Context, Decision, Engine, KeyEvent, Mode, MouseButton, Output};
use rekey_core::keys::{self, letter};
use rekey_core::{App, Command, Source, Sources};

#[derive(Debug, Default)]
pub struct Replay {
    /// What reaches Windows through the hook chain: events Rekey passed and events it sent.
    pub reaching: Vec<Event>,
    /// Every press and release in order, the harness's own included, as raw input sees them.
    pub raw: Vec<(Input, bool)>,
    pub commands: Vec<String>,
    /// How many of `reaching` each step produced.
    pub per_step: Vec<usize>,
}

pub fn replay(case: &Resolved, lang: LangHotkey) -> Replay {
    let mut engine = Engine::new(case.phase.config().groups, lang.engine());
    engine.set_cmd_space(case.phase.cmd_space().0);
    let ctx = Context {
        mode: match case.phase {
            Phase::Excluded => Mode::Excluded,
            Phase::Paused => Mode::Off,
            Phase::Defaults | Phase::CustomLauncher | Phase::GroupsOff | Phase::RemapPrograms => {
                Mode::Active
            }
        },
        app: App::Other,
    };
    let sources = Sources {
        remap_other_programs: case.phase.config().input.remap_other_programs,
        typed_tag: Some(crate::check::HARNESS_TAG),
    };
    let mut replay = Replay::default();
    let mut mouse_hook = false;
    for step in &case.steps {
        let before = replay.reaching.len();
        let tag = if step.program {
            crate::check::PROGRAM_TAG
        } else {
            crate::check::HARNESS_TAG
        };
        if sources.of(true, tag) == Source::OtherProgram {
            play_program_step(&mut engine, *step, &mut replay);
        } else {
            play_step(&mut engine, ctx, *step, &mut mouse_hook, &mut replay);
        }
        replay.per_step.push(replay.reaching.len() - before);
    }
    replay
}

/// Another program's step, which Rekey passes through unchanged.
fn play_program_step(engine: &mut Engine, step: Step, replay: &mut Replay) {
    replay.raw.push((step.input, step.down));
    match step.input {
        Input::Key(vk) => engine.on_other_program_key(KeyEvent {
            vk,
            scan: 0,
            down: step.down,
        }),
        // Rekey's mouse hook sees the click only while Cmd is held, which is when it counts.
        Input::Click if step.down => engine.on_other_input(),
        Input::Click => {}
    }
    replay.reaching.push(Event {
        input: step.input,
        down: step.down,
        origin: Origin::Program,
    });
}

fn play_step(
    engine: &mut Engine,
    ctx: Context,
    step: Step,
    mouse_hook: &mut bool,
    replay: &mut Replay,
) {
    replay.raw.push((step.input, step.down));
    let decision = match step.input {
        Input::Key(vk) => engine.on_key(
            KeyEvent {
                vk,
                scan: 0,
                down: step.down,
            },
            &ctx,
        ),
        Input::Click if *mouse_hook => engine.on_mouse_button(MouseButton::Left, step.down),
        Input::Click => Decision::Pass,
    };
    let outputs = match decision {
        Decision::Pass => {
            replay.reaching.push(Event {
                input: step.input,
                down: step.down,
                origin: Origin::Passed,
            });
            return;
        }
        Decision::Swallow(outputs) => outputs,
    };
    for output in outputs {
        let (input, down) = match output {
            Output::Key { vk, down } => (Input::Key(vk), down),
            Output::Mouse { down, .. } => (Input::Click, down),
            Output::Command(Command::MouseHook(on)) => {
                *mouse_hook = on;
                continue;
            }
            Output::Command(command) => {
                replay.commands.push(format!("{command:?}"));
                continue;
            }
        };
        replay.raw.push((input, down));
        replay.reaching.push(Event {
            input,
            down,
            origin: Origin::Sent,
        });
    }
}

const WINS: [u16; 2] = [keys::LWIN, keys::RWIN];
const OTHER_MODIFIERS: [u16; 6] = [
    keys::LCONTROL,
    keys::RCONTROL,
    keys::LSHIFT,
    keys::RSHIFT,
    keys::LMENU,
    keys::RMENU,
];

fn shell_shortcut(vk: u16) -> Option<&'static str> {
    match vk {
        keys::F11 => Some("Win+F11 opens the Xbox full screen experience"),
        v if v == letter('G') => Some("Win+G opens Game Bar"),
        _ => None,
    }
}

/// Why a stream would press Win+F11 or Win+G with no other modifier, if it would.
pub fn shell_trigger(stream: impl IntoIterator<Item = (Input, bool)>) -> Option<&'static str> {
    let mut held: Vec<u16> = Vec::new();
    for (input, down) in stream {
        let Input::Key(vk) = input else { continue };
        if down
            && let Some(why) = shell_shortcut(vk)
            && held.iter().any(|key| WINS.contains(key))
            && !held.iter().any(|key| OTHER_MODIFIERS.contains(key))
        {
            return Some(why);
        }
        held.retain(|key| *key != vk);
        if down {
            held.push(vk);
        }
    }
    None
}

/// Refuses a case whose replay could press Win+F11 or Win+G, as raw input or as Windows sees it.
pub fn check_safe(case: &Resolved, lang: LangHotkey) -> Result<(), String> {
    let replay = replay(case, lang);
    let reaching = replay
        .reaching
        .iter()
        .map(|event| (event.input, event.down));
    match shell_trigger(replay.raw.iter().copied()).or_else(|| shell_trigger(reaching)) {
        Some(why) => Err(format!("case {}: {why}", case.name)),
        None => Ok(()),
    }
}

/// Refuses ad hoc steps that press a Windows key and F11 or G anywhere.
pub fn check_steps(steps: &[Step]) -> Result<(), String> {
    let has = |wanted: &dyn Fn(u16) -> bool| {
        steps
            .iter()
            .any(|step| matches!(step.input, Input::Key(vk) if wanted(vk)))
    };
    if has(&|vk| WINS.contains(&vk)) && has(&|vk| shell_shortcut(vk).is_some()) {
        return Err(
            "steps that press a Windows key with F11 or G can open Game Bar or the \
                    Xbox full screen experience"
                .to_owned(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cases::CASES;
    use crate::check::judge;
    use crate::notation::{parse_steps, show};

    const LANGS: [LangHotkey; 3] = [
        LangHotkey::CtrlShift,
        LangHotkey::AltShift,
        LangHotkey::None,
    ];

    fn presses(text: &str) -> Vec<(Input, bool)> {
        parse_steps(text)
            .unwrap()
            .into_iter()
            .map(|step| (step.input, step.down))
            .collect()
    }

    fn ad_hoc(phase: Phase, steps: &str) -> Resolved {
        Resolved {
            name: "ad-hoc",
            phase,
            steps: parse_steps(steps).unwrap(),
            expect: Vec::new(),
            commands: Vec::new(),
        }
    }

    #[test]
    fn cases_match_the_engine() {
        let mut failures = Vec::new();
        for lang in LANGS {
            for case in CASES {
                let case = case.resolve(lang).unwrap();
                let replay = replay(&case, lang);
                let problems = judge(
                    &case.expect,
                    &replay.reaching,
                    &case.commands,
                    &replay.commands,
                );
                if !problems.is_empty() {
                    failures.push(format!(
                        "{} ({lang:?}): {}\n  expected {}\n  engine   {}",
                        case.name,
                        problems.join("; "),
                        show(&case.expect),
                        show(&replay.reaching)
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn win_with_f11_or_g_alone_triggers() {
        assert!(shell_trigger(presses("+LWin +F11 -F11 -LWin")).is_some());
        assert!(shell_trigger(presses("+RWin +G -G -RWin")).is_some());
        assert!(shell_trigger(presses("+LCtrl +LWin +F -LCtrl +F11")).is_some());
    }

    #[test]
    fn another_modifier_or_no_win_is_safe() {
        assert_eq!(
            shell_trigger(presses("+LCtrl +LWin +F11 -F11 -LWin -LCtrl")),
            None
        );
        assert_eq!(shell_trigger(presses("+LWin -LWin +F11 -F11")), None);
        assert_eq!(shell_trigger(presses("+G -G +F11 -F11")), None);
        assert_eq!(
            shell_trigger(presses("+LWin +LShift +G -G -LShift -LWin")),
            None
        );
    }

    #[test]
    fn excluded_mode_win_f11_is_refused() {
        let case = ad_hoc(Phase::Excluded, "+LWin +F11 -F11 -LWin");
        assert!(check_safe(&case, LangHotkey::CtrlShift).is_err());
        let case = ad_hoc(Phase::Excluded, "+LWin +C -C -LWin");
        assert!(check_safe(&case, LangHotkey::CtrlShift).is_ok());
    }

    #[test]
    fn table_cases_are_safe() {
        for lang in LANGS {
            for case in CASES {
                check_safe(&case.resolve(lang).unwrap(), lang).unwrap();
            }
        }
    }

    #[test]
    fn another_programs_win_f11_or_g_is_refused() {
        let case = ad_hoc(Phase::Defaults, "o+LWin o+G o-G o-LWin");
        assert!(check_safe(&case, LangHotkey::CtrlShift).is_err());
        let case = ad_hoc(Phase::Defaults, "+LCtrl o+LWin o+F11 o-F11 o-LWin -LCtrl");
        assert!(
            check_safe(&case, LangHotkey::CtrlShift).is_ok(),
            "Ctrl rides along"
        );
        let case = ad_hoc(Phase::Defaults, "+LWin o+F11 o-F11 -LWin");
        assert!(
            check_safe(&case, LangHotkey::CtrlShift).is_err(),
            "the harness's own Win reaches raw input"
        );
        assert!(check_steps(&parse_steps("o+RWin o+G o-G o-RWin").unwrap()).is_err());
    }

    #[test]
    fn ad_hoc_steps_with_win_and_f11_or_g_are_refused() {
        assert!(check_steps(&parse_steps("+LWin +F11 -F11 -LWin").unwrap()).is_err());
        assert!(check_steps(&parse_steps("+RWin -RWin +G -G").unwrap()).is_err());
        assert!(check_steps(&parse_steps("+LCtrl +LWin +F -F -LWin -LCtrl").unwrap()).is_ok());
        assert!(check_steps(&parse_steps("+F11 -F11").unwrap()).is_ok());
    }
}
