//! Plays the case table through the engine alone, with no hooks, so a change to the engine
//! that the live run would catch fails `cargo test` first.

mod tests {
    use crate::cases::{CASES, Phase};
    use crate::check::judge;
    use crate::lang::LangHotkey;
    use crate::notation::{Event, Input, Origin, show};
    use rekey_core::engine::{Context, Decision, Engine, KeyEvent, Mode, MouseButton, Output};
    use rekey_core::{App, Command};

    fn engine_lang(lang: LangHotkey) -> rekey_core::LangHotkey {
        match lang {
            LangHotkey::CtrlShift => rekey_core::LangHotkey::CtrlShift,
            LangHotkey::AltShift => rekey_core::LangHotkey::AltShift,
            LangHotkey::None => rekey_core::LangHotkey::None,
        }
    }

    #[test]
    fn cases_match_the_engine() {
        let mut failures = Vec::new();
        for lang in [
            LangHotkey::CtrlShift,
            LangHotkey::AltShift,
            LangHotkey::None,
        ] {
            for case in CASES {
                let case = case.resolve(lang).unwrap();
                let config = case.phase.config();
                let mut engine = Engine::new(config.groups, engine_lang(lang));
                let ctx = Context {
                    mode: if case.phase == Phase::Game {
                        Mode::Game
                    } else {
                        Mode::Active
                    },
                    app: App::Other,
                };
                let mut events = Vec::new();
                let mut commands = Vec::new();
                let mut mouse_hook = false;
                for step in &case.steps {
                    let decision = match step.input {
                        Input::Key(vk) => engine.on_key(
                            KeyEvent {
                                vk,
                                scan: 0,
                                down: step.down,
                            },
                            &ctx,
                        ),
                        Input::Click if mouse_hook => {
                            engine.on_mouse_button(MouseButton::Left, step.down)
                        }
                        Input::Click => Decision::Pass,
                    };
                    let outputs = match decision {
                        Decision::Pass => {
                            events.push(Event {
                                input: step.input,
                                down: step.down,
                                origin: Origin::Passed,
                            });
                            continue;
                        }
                        Decision::Swallow(outputs) => outputs,
                    };
                    for output in outputs {
                        match output {
                            Output::Key { vk, down } => events.push(Event {
                                input: Input::Key(vk),
                                down,
                                origin: Origin::Sent,
                            }),
                            Output::Mouse { down, .. } => events.push(Event {
                                input: Input::Click,
                                down,
                                origin: Origin::Sent,
                            }),
                            Output::Command(Command::MouseHook(on)) => mouse_hook = on,
                            Output::Command(command) => commands.push(format!("{command:?}")),
                        }
                    }
                }
                let problems = judge(&case.expect, &events, &case.commands, &commands);
                if !problems.is_empty() {
                    failures.push(format!(
                        "{} ({lang:?}): {}\n  expected {}\n  engine   {}",
                        case.name,
                        problems.join("; "),
                        show(&case.expect),
                        show(&events)
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
