//! The live cases: what the harness presses and exactly what should come out of rekey.
//!
//! Expectations follow `docs/design.md`. `{lang}` stands for the language switch, which
//! depends on the hot key set in Windows.

use crate::lang::LangHotkey;
use crate::notation::{Event, Step, parse_events, parse_steps};
use rekey_core::launcher::{self, PowerToys};
use rekey_core::{Chord, CmdSpace, Config, Exclusions, Groups, Hotkey, Launcher};

/// The config a case runs under. Phases run in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    Defaults,
    /// Cmd+Space sends a custom shortcut, Ctrl+Alt+K.
    CustomLauncher,
    /// The harness's own program is an excluded app.
    Excluded,
    /// `apps_windows`, `typography`, and `language_switch` are off.
    GroupsOff,
    /// Keys from other programs get remapped like typing.
    RemapPrograms,
    /// The defaults, with Rekey paused through its window message.
    Paused,
}

impl Phase {
    pub fn config(self) -> Config {
        // The default launcher follows the PowerToys settings of whoever runs the harness, so
        // every phase pins one.
        let mut config = Config {
            launcher: Launcher {
                cmd_space: CmdSpace::Search,
                custom: None,
            },
            ..Config::default()
        };
        match self {
            Self::Defaults | Self::Paused => {}
            Self::CustomLauncher => {
                config.launcher = Launcher {
                    cmd_space: CmdSpace::Custom,
                    custom: Some(Hotkey {
                        ctrl: true,
                        alt: true,
                        code: rekey_core::keys::letter('K'),
                        ..Hotkey::default()
                    }),
                };
            }
            Self::Excluded => {
                config.exclusions = Exclusions {
                    apps: vec![crate::PROGRAM.to_owned()],
                    ..Exclusions::default()
                };
            }
            Self::GroupsOff => {
                config.groups = Groups {
                    apps_windows: false,
                    typography: false,
                    language_switch: false,
                    ..Groups::default()
                };
            }
            Self::RemapPrograms => config.input.remap_other_programs = true,
        }
        config
    }

    /// What Cmd+Space sends under this phase's config, and the name Rekey logs for it.
    pub fn cmd_space(self) -> (Chord, &'static str) {
        let (chord, source) = launcher::resolve(&self.config().launcher, &PowerToys::default());
        (chord, source.name())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Case {
    pub name: &'static str,
    pub phase: Phase,
    pub inject: &'static str,
    pub expect: &'static str,
    pub commands: &'static [&'static str],
}

/// A case with its text parsed and `{lang}` filled in.
#[derive(Debug)]
pub struct Resolved {
    pub name: &'static str,
    pub phase: Phase,
    pub steps: Vec<Step>,
    pub expect: Vec<Event>,
    pub commands: Vec<String>,
}

const LANG: &str = "{lang}";

impl Case {
    pub fn resolve(&self, lang: LangHotkey) -> Result<Resolved, String> {
        let mut commands: Vec<String> = self.commands.iter().map(|c| (*c).to_owned()).collect();
        let expect = if self.expect.contains(LANG) {
            let (stream, command) = lang.switch();
            commands.extend(command.map(str::to_owned));
            self.expect.replace(LANG, stream)
        } else {
            self.expect.to_owned()
        };
        let context = |error: String| format!("case {}: {error}", self.name);
        Ok(Resolved {
            name: self.name,
            phase: self.phase,
            steps: parse_steps(self.inject).map_err(context)?,
            expect: parse_events(&expect).map_err(context)?,
            commands,
        })
    }
}

const fn case(
    name: &'static str,
    inject: &'static str,
    expect: &'static str,
    commands: &'static [&'static str],
) -> Case {
    Case {
        name,
        phase: Phase::Defaults,
        inject,
        expect,
        commands,
    }
}

const fn in_phase(phase: Phase, case: Case) -> Case {
    Case { phase, ..case }
}

const NONE: &[&str] = &[];

#[rustfmt::skip]
pub const CASES: &[Case] = &[
    case("typing", "+H -H +I -I +LShift +1 -1 -LShift", "p+H p-H p+I p-I p+LShift p+1 p-1 p-LShift", NONE),
    case("cmd-tap", "+LWin -LWin", "", NONE),
    case("cmd-c", "+LWin +C -C -LWin", "s+LCtrl s+C s-C s-LCtrl", NONE),
    case("cmd-c-v", "+LWin +C -C +V -V -LWin", "s+LCtrl s+C s-C p+V p-V s-LCtrl", NONE),
    case("cmd-up-before-key", "+LWin +C -LWin -C", "s+LCtrl s+C s-LCtrl s-C", NONE),
    case("cmd-shift-t", "+LWin +LShift +T -T -LShift -LWin", "p+LShift s+LCtrl s+T s-T p-LShift s-LCtrl", NONE),
    case("cmd-q", "+LWin +Q -Q -LWin", "s+LAlt s+F4 s-F4 s-LAlt", NONE),
    case("cmd-tab-tab", "+LWin +Tab -Tab +Tab -Tab -LWin", "s+LAlt s+Tab s-Tab p+Tab p-Tab s-LAlt", NONE),
    case("cmd-left", "+LWin +Left -Left -LWin", "s+Home s-Home", NONE),
    case("cmd-shift-left", "+LWin +LShift +Left -Left -LShift -LWin", "p+LShift s+Home s-Home p-LShift", NONE),
    case("cmd-up", "+LWin +Up -Up -LWin", "s+LCtrl s+Home s-Home s-LCtrl", NONE),
    case("cmd-backspace", "+LWin +Back -Back -LWin", "s+LShift s+Home s-Home s-LShift s+Back s-Back", NONE),
    case("cmd-delete", "+LWin +Del -Del -LWin", "s+LShift s+End s-End s-LShift s+Del s-Del", NONE),
    case("cmd-lbracket", "+LWin +LBracket -LBracket -LWin", "s+LAlt s+Left s-Left s-LAlt", NONE),
    case("cmd-rbracket", "+LWin +RBracket -RBracket -LWin", "s+LAlt s+Right s-Right s-LAlt", NONE),
    case("cmd-shift-lbracket", "+LWin +LShift +LBracket -LBracket -LShift -LWin", "p+LShift s+LCtrl s+Tab s-Tab p-LShift s-LCtrl", NONE),
    case("cmd-space", "+LWin +Space -Space -LWin", "s+LWin s+S s-S s-LWin", NONE),
    case("cmd-h", "+LWin +H -H -LWin", "", &["Minimize"]),
    case("cmd-grave", "+LWin +Grave -Grave -LWin", "", &["NextAppWindow"]),
    case("ctrl-cmd-r", "+LCtrl +LWin +R -R -LWin -LCtrl", "p+LCtrl s-LCtrl s+LWin s+R s-R s-LWin s+LCtrl p-LCtrl", NONE),
    case("ctrl-cmd-q", "+LCtrl +LWin +Q -Q -LWin -LCtrl", "p+LCtrl p-LCtrl", &["Lock"]),
    case("ctrl-cmd-f", "+LCtrl +LWin +F -F -LWin -LCtrl", "p+LCtrl s-LCtrl s+F11 s-F11 s+LCtrl p-LCtrl", NONE),
    case("ctrl-cmd-f-ctrl-first", "+LCtrl +LWin +F -F -LCtrl -LWin", "p+LCtrl p-LCtrl s+F11 s-F11", NONE),
    case("ctrl-cmd-f11", "+LCtrl +LWin +F11 -F11 -LWin -LCtrl", "p+LCtrl p-LCtrl", NONE),
    case("ctrl-cmd-g", "+LCtrl +LWin +G -G -LWin -LCtrl", "p+LCtrl p-LCtrl", NONE),
    case("ctrl-cmd-space", "+LCtrl +LWin +Space -Space -LWin -LCtrl", "p+LCtrl s-LCtrl s+LWin s+Period s-Period s-LWin s+LCtrl p-LCtrl", NONE),
    case("ctrl-cmd-tap", "+LCtrl +LWin -LWin -LCtrl", "p+LCtrl s-LCtrl s+LWin s-LWin s+LCtrl p-LCtrl", NONE),
    case("ctrl-cmd-tap-ctrl-up-first", "+LCtrl +LWin -LCtrl -LWin", "p+LCtrl p-LCtrl s+LWin s-LWin", NONE),
    case("ctrl-cmd-click", "+LCtrl +LWin +Click -Click -LWin -LCtrl", "p+LCtrl p+Click p-Click p-LCtrl", NONE),
    case("cmd-shift-3", "+LWin +LShift +3 -3 -LWin -LShift", "p+LShift s-LShift s+LWin s+PrtScn s-PrtScn s-LWin s+LShift p-LShift", NONE),
    case("cmd-shift-4", "+LWin +LShift +4 -4 -LWin -LShift", "p+LShift s+LWin s+S s-S s-LWin p-LShift", NONE),
    case("cmd-esc", "+LWin +Esc -Esc -LWin", "", NONE),
    case("cmd-shift-esc", "+LWin +LShift +Esc -Esc -LShift -LWin", "p+LShift s+LCtrl s+Esc s-Esc p-LShift s-LCtrl", NONE),
    case("cmd-tab-then-option", "+LWin +Tab -Tab +LAlt -LWin -LAlt", "s+LAlt s+Tab s-Tab s-LAlt", NONE),
    case("option-cmd-k", "+LAlt +LWin +K -K -LWin -LAlt", "p+LAlt s+LCtrl s+K s-K s-LCtrl p-LAlt", NONE),
    case("option-cmd-i", "+LAlt +LWin +I -I -LWin -LAlt", "p+LAlt s+Dummy s-Dummy s-LAlt s+LShift s+LCtrl s+I s-I s-LShift s-LCtrl s+LAlt s+Dummy s-Dummy s-LAlt", NONE),
    case("cmd-option-i", "+LWin +LAlt +I -I -LAlt -LWin", "p+LAlt s+Dummy s-Dummy s-LAlt s+LShift s+LCtrl s+I s-I s-LShift s-LCtrl", NONE),
    case("option-left", "+LAlt +Left -Left -LAlt", "p+LAlt s+Dummy s-Dummy s-LAlt s+LCtrl s+Left s-Left s-LCtrl", NONE),
    case("option-backspace", "+LAlt +Back -Back -LAlt", "p+LAlt s+Dummy s-Dummy s-LAlt s+LCtrl s+Back s-Back s-LCtrl", NONE),
    case("option-shift-up", "+LAlt +LShift +Up -Up -LShift -LAlt", "p+LAlt p+LShift s+Dummy s-Dummy s-LAlt s+LCtrl s+Up s-Up p-LShift s-LCtrl", NONE),
    case("option-up", "+LAlt +Up -Up -LAlt", "p+LAlt p+Up p-Up p-LAlt", NONE),
    case("option-e", "+LAlt +E -E -LAlt", "p+LAlt s+Dummy s-Dummy s-LAlt s+RAlt s+E s-E s-RAlt", NONE),
    case("option-tap", "+LAlt -LAlt", "p+LAlt s+Dummy s-Dummy s-LAlt", NONE),
    case("option-tab", "+LAlt +Tab -Tab -LAlt", "p+LAlt p+Tab p-Tab p-LAlt", NONE),
    case("capslock", "+Caps -Caps", LANG, NONE),
    case("ctrl-capslock", "+LCtrl +Caps -Caps -LCtrl", "p+LCtrl s+Caps s-Caps p-LCtrl", NONE),
    case("cmd-click", "+LWin +Click -Click -LWin", "s+LCtrl s+Click p-Click s-LCtrl", NONE),
    case("program-win-tab", "o+LWin o+Tab o-Tab o-LWin", "o+LWin o+Tab o-Tab o-LWin", NONE),
    case("cmd-held-program-tab", "+LWin o+Tab o-Tab +C -C -LWin", "o+Tab o-Tab s+LCtrl s+C s-C s-LCtrl", NONE),
    case("program-ctrl-up-mid-cmd", "+LWin +C -C o+LCtrl o-LCtrl +V -V -LWin", "s+LCtrl s+C s-C o+LCtrl o-LCtrl s+LCtrl s+V s-V s-LCtrl", NONE),
    case("program-click-under-cmd", "+LWin o+Click o-Click -LWin", "o+Click o-Click", NONE),
    case("program-restores-shift", "+LShift o-LShift o+X o-X o+LShift -LShift", "p+LShift o-LShift o+X o-X o+LShift p-LShift", NONE),
    case("program-shift-up-under-right-shift", "+RShift o+RShift o-RShift +C -C -RShift", "p+RShift o+RShift o-RShift s+RShift s+C s-C p-RShift", NONE),
    case("ctrl-cmd-program-click", "+LCtrl +LWin o+Click o-Click -LWin -LCtrl", "p+LCtrl o+Click o-Click p-LCtrl", NONE),
    in_phase(Phase::CustomLauncher, case("custom-cmd-space", "+LWin +Space -Space -LWin", "s+LCtrl s+LAlt s+K s-K s-LCtrl s-LAlt", NONE)),
    in_phase(Phase::Excluded, case("excluded-cmd-c", "+LWin +C -C -LWin", "p+LWin p+C p-C p-LWin", NONE)),
    in_phase(Phase::Excluded, case("excluded-option-e", "+LAlt +E -E -LAlt", "p+LAlt p+E p-E p-LAlt", NONE)),
    in_phase(Phase::Excluded, case("excluded-option-tap", "+LAlt -LAlt", "p+LAlt p-LAlt", NONE)),
    in_phase(Phase::Excluded, case("excluded-capslock", "+Caps -Caps", LANG, NONE)),
    in_phase(Phase::GroupsOff, case("off-cmd-q", "+LWin +Q -Q -LWin", "s+LWin s+Q s-Q s-LWin", NONE)),
    in_phase(Phase::GroupsOff, case("off-option-e", "+LAlt +E -E -LAlt", "p+LAlt p+E p-E p-LAlt", NONE)),
    in_phase(Phase::GroupsOff, case("off-capslock", "+Caps -Caps", "p+Caps p-Caps", NONE)),
    in_phase(Phase::RemapPrograms, case("remapped-program-win-tab", "o+LWin o+Tab o-Tab o-LWin", "s+LAlt s+Tab s-Tab s-LAlt", NONE)),
    in_phase(Phase::Paused, case("paused-cmd-c", "+LWin +C -C -LWin", "p+LWin p+C p-C p-LWin", NONE)),
    in_phase(Phase::Paused, case("paused-option-tap", "+LAlt -LAlt", "p+LAlt p-LAlt", NONE)),
    in_phase(Phase::Paused, case("paused-capslock", "+Caps -Caps", "p+Caps p-Caps", NONE)),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::left_down;
    use crate::notation::Origin;

    const LANGS: [LangHotkey; 3] = [
        LangHotkey::CtrlShift,
        LangHotkey::AltShift,
        LangHotkey::None,
    ];

    #[test]
    fn every_case_parses() {
        for lang in LANGS {
            for case in CASES {
                case.resolve(lang).unwrap();
            }
        }
    }

    #[test]
    fn names_are_unique() {
        for (i, case) in CASES.iter().enumerate() {
            assert!(
                CASES[i + 1..].iter().all(|other| other.name != case.name),
                "{}",
                case.name
            );
        }
    }

    #[test]
    fn phases_are_in_order() {
        assert!(CASES.windows(2).all(|pair| pair[0].phase <= pair[1].phase));
    }

    #[test]
    fn injections_and_expectations_balance() {
        for case in CASES {
            let resolved = case.resolve(LangHotkey::CtrlShift).unwrap();
            let pressed: Vec<Event> = resolved
                .steps
                .iter()
                .map(|step| Event {
                    input: step.input,
                    down: step.down,
                    origin: Origin::Passed,
                })
                .collect();
            assert!(
                left_down(&pressed).is_empty(),
                "{} leaves a key down",
                case.name
            );
            assert!(
                left_down(&resolved.expect).is_empty(),
                "{} expects a stuck key",
                case.name
            );
        }
    }

    #[test]
    fn lang_fills_in() {
        let caps = CASES.iter().find(|case| case.name == "capslock").unwrap();
        let ctrl_shift = caps.resolve(LangHotkey::CtrlShift).unwrap();
        assert_eq!(ctrl_shift.expect.len(), 4);
        assert_eq!(ctrl_shift.commands, Vec::<String>::new());
        let none = caps.resolve(LangHotkey::None).unwrap();
        assert_eq!(none.expect, []);
        assert_eq!(none.commands, ["SwitchLanguage"]);
    }

    #[test]
    fn phase_configs() {
        assert_eq!(Phase::Defaults.config().groups, Groups::default());
        assert_eq!(
            Phase::Defaults.config().launcher.cmd_space,
            CmdSpace::Search
        );
        assert_eq!(Phase::Defaults.cmd_space().1, "search");
        assert_eq!(Phase::CustomLauncher.cmd_space().1, "custom");
        assert_eq!(Phase::Excluded.config().exclusions.apps, [crate::PROGRAM]);
        assert!(!Phase::GroupsOff.config().groups.typography);
        assert!(Phase::RemapPrograms.config().input.remap_other_programs);
        assert!(!Phase::Defaults.config().input.remap_other_programs);
    }
}
