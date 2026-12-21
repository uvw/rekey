//! What Cmd+Space opens: Windows Search, the launcher from `PowerToys`, or a shortcut the user
//! picks.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::keys::{self, letter};
use crate::mods::{ModKeys, Mods};
use crate::rules::{Chord, chord};

/// The `cmd_space` setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CmdSpace {
    /// The `PowerToys` launcher when it's on, otherwise Windows Search.
    #[default]
    Auto,
    Search,
    /// The `PowerToys` launcher, whether or not `PowerToys` says it's on.
    PowerToys,
    Custom,
}

/// A shortcut, with the field names `PowerToys` writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Hotkey {
    pub win: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The virtual-key code.
    pub code: u16,
}

impl Hotkey {
    /// The chord to send, when the shortcut has a key and a modifier other than Shift, and
    /// Rekey may send it.
    pub fn chord(self) -> Option<Chord> {
        self.shaped().filter(|_| !self.banned())
    }

    /// Whether Rekey refuses to send the shortcut even though it has a key and a modifier: a
    /// mouse button, or a chord the key rules never send. Win+G and Win+F11 open the Game Bar
    /// and the Xbox full screen experience, and Ctrl+Esc opens Start.
    pub fn banned(self) -> bool {
        const MOUSE_BUTTONS: [u16; 5] = [0x01, 0x02, 0x04, 0x05, 0x06];
        const PACKET: u16 = 0xE7;
        MOUSE_BUTTONS.contains(&self.code)
            || self.code == PACKET
            || (self.win && (self.code == keys::F11 || self.code == letter('G')))
            || (self.ctrl && !self.shift && !self.alt && !self.win && self.code == keys::ESCAPE)
    }

    fn shaped(self) -> Option<Chord> {
        let valid = (1..=254).contains(&self.code)
            && (self.win || self.ctrl || self.alt)
            && ModKeys::from_vk(self.code).is_none()
            && !matches!(self.code, keys::SHIFT | keys::CONTROL | keys::MENU);
        valid.then(|| {
            let mods = Mods::when(self.win, Mods::WIN)
                | Mods::when(self.ctrl, Mods::CTRL)
                | Mods::when(self.alt, Mods::ALT)
                | Mods::when(self.shift, Mods::SHIFT);
            chord(mods, self.code)
        })
    }
}

/// `[launcher]` in the config.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Launcher {
    pub cmd_space: CmdSpace,
    /// The shortcut for `cmd_space = "custom"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom: Option<Hotkey>,
}

/// Which launcher Cmd+Space ended up opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Search,
    CommandPalette,
    PowerToysRun,
    Custom,
}

impl Source {
    /// The name the settings window and the log use.
    pub fn name(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::CommandPalette => "cmdpal",
            Self::PowerToysRun => "run",
            Self::Custom => "custom",
        }
    }
}

/// Windows Search, which Cmd+Space opens when nothing else applies.
pub const SEARCH: Chord = chord(Mods::WIN, letter('S'));

/// Command Palette's shortcut until the user changes it: Win+Alt+Space.
const COMMAND_PALETTE_DEFAULT: Hotkey = Hotkey {
    win: true,
    ctrl: false,
    alt: true,
    shift: false,
    code: keys::SPACE,
};

/// `PowerToys` Run's shortcut until the user changes it: Alt+Space.
const RUN_DEFAULT: Hotkey = Hotkey {
    win: false,
    ctrl: false,
    alt: true,
    shift: false,
    code: keys::SPACE,
};

/// Which launcher processes run. A launcher's shortcut does nothing while its process is
/// gone, even when `PowerToys` lists the module as on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Running {
    /// `PowerToys.exe`, which runs `PowerToys` Run.
    pub powertoys: bool,
    /// `Microsoft.CmdPal.UI.exe`, from `PowerToys` or installed on its own.
    pub command_palette: bool,
}

impl Running {
    pub const POWERTOYS_EXE: &str = "PowerToys.exe";
    pub const COMMAND_PALETTE_EXE: &str = "Microsoft.CmdPal.UI.exe";

    /// Which launchers run, from the file names of the running processes.
    pub fn from_processes<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut running = Self::default();
        for name in names {
            running.powertoys |= name.eq_ignore_ascii_case(Self::POWERTOYS_EXE);
            running.command_palette |= name.eq_ignore_ascii_case(Self::COMMAND_PALETTE_EXE);
        }
        running
    }
}

/// The text of the `PowerToys` settings files, each `None` when it's missing or unreadable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerToys {
    /// `Microsoft\PowerToys\settings.json`, which says which modules are on.
    pub general: Option<String>,
    /// Command Palette's `LocalState\settings.json`.
    pub command_palette: Option<String>,
    /// `Microsoft\PowerToys\PowerToys Run\settings.json`.
    pub run: Option<String>,
    /// Which launchers run, which the caller fills in.
    pub running: Running,
}

const GENERAL: &str = r"Microsoft\PowerToys\settings.json";
const COMMAND_PALETTE: &str =
    r"Packages\Microsoft.CommandPalette_8wekyb3d8bbwe\LocalState\settings.json";
const RUN: &str = r"Microsoft\PowerToys\PowerToys Run\settings.json";

impl PowerToys {
    /// The files under `local`, the user's `%LOCALAPPDATA%`.
    pub fn paths(local: &Path) -> [std::path::PathBuf; 3] {
        [GENERAL, COMMAND_PALETTE, RUN].map(|file| local.join(file))
    }

    /// Reads the files under `local`. Each is small; a missing one reads as `None`.
    pub fn read(local: &Path) -> Self {
        let [general, command_palette, run] =
            Self::paths(local).map(|path| std::fs::read_to_string(path).ok());
        Self {
            general,
            command_palette,
            run,
            running: Running::default(),
        }
    }

    /// Whether `PowerToys` has a module on, by its name in the `enabled` map.
    fn enabled(&self, module: &str) -> bool {
        parse(self.general.as_deref())
            .and_then(|json| json.get("enabled")?.get(module)?.as_bool())
            .unwrap_or(false)
    }

    /// Command Palette's shortcut: from its settings file, or its default when the file
    /// doesn't set one.
    fn command_palette_hotkey(&self) -> Option<Hotkey> {
        setting(self.command_palette.as_deref(), &["Hotkey"]).or(COMMAND_PALETTE_DEFAULT)
    }

    /// `PowerToys` Run's shortcut: from its settings file, or its default when the file
    /// doesn't set one.
    fn run_hotkey(&self) -> Option<Hotkey> {
        setting(self.run.as_deref(), &RUN_SETTING).or(RUN_DEFAULT)
    }

    /// Command Palette runs, whether `PowerToys` started it or it's installed on its own.
    fn command_palette_on(&self) -> bool {
        self.running.command_palette
    }

    fn run_on(&self) -> bool {
        self.running.powertoys && self.enabled("PowerToys Run")
    }
}

const RUN_SETTING: [&str; 2] = ["properties", "open_powerlauncher"];

/// What a settings file says about a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Setting {
    /// The file or the setting is missing.
    Missing,
    Unreadable,
    Set(Hotkey),
}

impl Setting {
    /// The shortcut, `default` when it's missing, or `None` when it's unreadable.
    fn or(self, default: Hotkey) -> Option<Hotkey> {
        match self {
            Self::Missing => Some(default),
            Self::Unreadable => None,
            Self::Set(hotkey) => Some(hotkey),
        }
    }

    fn set(self) -> Option<Hotkey> {
        match self {
            Self::Set(hotkey) => Some(hotkey),
            Self::Missing | Self::Unreadable => None,
        }
    }
}

/// The shortcut at `path` in a settings file's `text`.
fn setting(text: Option<&str>, path: &[&str]) -> Setting {
    let Some(text) = text else {
        return Setting::Missing;
    };
    let Some(json) = parse(Some(text)) else {
        return Setting::Unreadable;
    };
    let Some(value) = path.iter().try_fold(&json, |value, key| value.get(key)) else {
        return Setting::Missing;
    };
    serde_json::from_value::<Hotkey>(value.clone()).map_or(Setting::Unreadable, Setting::Set)
}

fn parse(text: Option<&str>) -> Option<Value> {
    // Some PowerToys files start with a byte order mark.
    serde_json::from_str(text?.trim_start_matches('\u{feff}')).ok()
}

/// What Cmd+Space sends, where it came from, and the shortcut Rekey refused, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub chord: Chord,
    pub source: Source,
    /// A shortcut Rekey never sends, such as Win+G, and whose it was. Cmd+Space then opens
    /// Search.
    pub refused: Option<(Source, Hotkey)>,
}

/// The chord Cmd+Space sends, and where it came from.
pub fn resolve(launcher: &Launcher, powertoys: &PowerToys) -> (Chord, Source) {
    let resolved = resolve_in_full(launcher, powertoys);
    (resolved.chord, resolved.source)
}

/// [`resolve`], with the shortcut it refused.
pub fn resolve_in_full(launcher: &Launcher, powertoys: &PowerToys) -> Resolved {
    let command_palette = || (Source::CommandPalette, powertoys.command_palette_hotkey());
    let run = || (Source::PowerToysRun, powertoys.run_hotkey());
    let running = || {
        if powertoys.command_palette_on() {
            Some(command_palette())
        } else if powertoys.run_on() {
            Some(run())
        } else {
            None
        }
    };
    let wanted = match launcher.cmd_space {
        CmdSpace::Search => None,
        CmdSpace::Custom => Some((Source::Custom, launcher.custom)),
        CmdSpace::Auto => running(),
        // A launcher that runs wins. Otherwise the shortcut a settings file sets, so the
        // choice holds while PowerToys says the module is off.
        CmdSpace::PowerToys => running().or_else(|| {
            let palette = setting(powertoys.command_palette.as_deref(), &["Hotkey"]).set();
            let run_file = setting(powertoys.run.as_deref(), &RUN_SETTING).set();
            palette
                .map(|hotkey| (Source::CommandPalette, Some(hotkey)))
                .or_else(|| run_file.map(|hotkey| (Source::PowerToysRun, Some(hotkey))))
        }),
    };
    let search = Resolved {
        chord: SEARCH,
        source: Source::Search,
        refused: None,
    };
    let Some((source, Some(hotkey))) = wanted else {
        return search;
    };
    match hotkey.chord() {
        Some(chord) => Resolved {
            chord,
            source,
            refused: None,
        },
        None if hotkey.shaped().is_some() => Resolved {
            refused: Some((source, hotkey)),
            ..search
        },
        None => search,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GENERAL_ON: &str = r#"{"startup":true,"enabled":{"CmdPal":true,"PowerToys Run":false}}"#;
    const BOTH_OFF: &str = r#"{"enabled":{"CmdPal":false,"PowerToys Run":false}}"#;
    const RUN_ON: &str = r#"{"enabled":{"CmdPal":false,"PowerToys Run":true}}"#;
    const PALETTE: &str = "\u{feff}{\"Hotkey\":{\"win\":true,\"ctrl\":false,\"alt\":false,\
                           \"shift\":false,\"code\":32,\"key\":\"\"},\"UseLowLevelGlobalHotkey\":true}";
    const RUN_FILE: &str = r#"{"properties":{"open_powerlauncher":{"win":false,"ctrl":false,"alt":true,"shift":false,"code":32,"key":""}}}"#;

    const BOTH_RUN: Running = Running {
        powertoys: true,
        command_palette: true,
    };

    fn files(general: &str) -> PowerToys {
        PowerToys {
            general: Some(general.to_owned()),
            command_palette: Some(PALETTE.to_owned()),
            run: Some(RUN_FILE.to_owned()),
            running: BOTH_RUN,
        }
    }

    /// `PowerToys`' files with only the launchers `PowerToys` lists as on running.
    fn running_as_listed(general: &str) -> PowerToys {
        let mut files = files(general);
        files.running = Running {
            powertoys: true,
            command_palette: files.enabled("CmdPal"),
        };
        files
    }

    fn auto() -> Launcher {
        Launcher::default()
    }

    const WIN_SPACE: Chord = chord(Mods::WIN, keys::SPACE);
    const ALT_SPACE: Chord = chord(Mods::ALT, keys::SPACE);

    #[test]
    fn automatic_picks_the_launcher_powertoys_has_on() {
        assert_eq!(
            resolve(&auto(), &running_as_listed(GENERAL_ON)),
            (WIN_SPACE, Source::CommandPalette)
        );
        assert_eq!(
            resolve(&auto(), &running_as_listed(RUN_ON)),
            (ALT_SPACE, Source::PowerToysRun)
        );
        assert_eq!(
            resolve(&auto(), &running_as_listed(BOTH_OFF)),
            (SEARCH, Source::Search)
        );
        assert_eq!(
            resolve(&auto(), &PowerToys::default()),
            (SEARCH, Source::Search),
            "no PowerToys"
        );
    }

    #[test]
    fn automatic_skips_a_launcher_that_isnt_running() {
        let mut stopped = files(GENERAL_ON);
        stopped.running = Running::default();
        assert_eq!(resolve(&auto(), &stopped), (SEARCH, Source::Search));
        let mut run = files(RUN_ON);
        run.running = Running {
            powertoys: false,
            command_palette: false,
        };
        assert_eq!(resolve(&auto(), &run), (SEARCH, Source::Search));
    }

    #[test]
    fn command_palette_on_its_own_counts_as_on() {
        let standalone = PowerToys {
            general: None,
            command_palette: Some(PALETTE.to_owned()),
            run: None,
            running: Running {
                powertoys: false,
                command_palette: true,
            },
        };
        assert_eq!(
            resolve(&auto(), &standalone),
            (WIN_SPACE, Source::CommandPalette)
        );
    }

    #[test]
    fn a_missing_shortcut_means_the_launchers_default() {
        let mut palette = files(GENERAL_ON);
        palette.command_palette = Some(r#"{"UseLowLevelGlobalHotkey":true}"#.to_owned());
        assert_eq!(
            resolve(&auto(), &palette),
            (
                chord(Mods::WIN | Mods::ALT, keys::SPACE),
                Source::CommandPalette
            )
        );
        palette.command_palette = None;
        assert_eq!(
            resolve(&auto(), &palette).0,
            chord(Mods::WIN | Mods::ALT, keys::SPACE),
            "no settings file yet"
        );
        let mut run = running_as_listed(RUN_ON);
        run.run = None;
        assert_eq!(resolve(&auto(), &run), (ALT_SPACE, Source::PowerToysRun));
    }

    #[test]
    fn shortcuts_the_rules_never_send_fall_back_to_search() {
        let hotkey = |win, ctrl, code| Hotkey {
            win,
            ctrl,
            code,
            ..Hotkey::default()
        };
        for banned in [
            hotkey(true, false, letter('G')),
            hotkey(true, false, keys::F11),
            hotkey(true, true, letter('G')),
            hotkey(false, true, 0x01),
            hotkey(true, false, 0x05),
            hotkey(false, true, keys::ESCAPE),
        ] {
            let json = serde_json::to_string(&banned).unwrap();
            let mut palette = files(GENERAL_ON);
            palette.command_palette = Some(format!(r#"{{"Hotkey":{json}}}"#));
            assert_eq!(
                resolve_in_full(&auto(), &palette),
                Resolved {
                    chord: SEARCH,
                    source: Source::Search,
                    refused: Some((Source::CommandPalette, banned)),
                },
                "{banned:?}"
            );
            let custom = Launcher {
                cmd_space: CmdSpace::Custom,
                custom: Some(banned),
            };
            assert_eq!(
                resolve_in_full(&custom, &PowerToys::default()).refused,
                Some((Source::Custom, banned))
            );
        }
        let task_manager = Hotkey {
            shift: true,
            ..hotkey(false, true, keys::ESCAPE)
        };
        assert!(task_manager.chord().is_some(), "Ctrl+Shift+Esc is fine");
    }

    #[test]
    fn running_launchers_come_from_process_names() {
        assert_eq!(
            Running::from_processes(["explorer.exe", "powertoys.exe"]),
            Running {
                powertoys: true,
                command_palette: false,
            }
        );
        assert_eq!(
            Running::from_processes(["Microsoft.CmdPal.UI.exe"]),
            Running {
                powertoys: false,
                command_palette: true,
            }
        );
    }

    #[test]
    fn a_broken_or_empty_hotkey_falls_back_to_search() {
        let mut broken = files(GENERAL_ON);
        broken.command_palette = Some("{\"Hotkey\":{\"code\":0}}".to_owned());
        assert_eq!(resolve(&auto(), &broken), (SEARCH, Source::Search));
        broken.command_palette = Some("not json".to_owned());
        assert_eq!(resolve(&auto(), &broken), (SEARCH, Source::Search));
    }

    #[test]
    fn the_other_choices() {
        let search = Launcher {
            cmd_space: CmdSpace::Search,
            ..auto()
        };
        assert_eq!(
            resolve(&search, &files(GENERAL_ON)),
            (SEARCH, Source::Search)
        );
        let powertoys = Launcher {
            cmd_space: CmdSpace::PowerToys,
            ..auto()
        };
        let mut off = files(BOTH_OFF);
        off.running = Running::default();
        assert_eq!(
            resolve(&powertoys, &off),
            (WIN_SPACE, Source::CommandPalette),
            "even with PowerToys saying it's off"
        );
        let custom = |hotkey| Launcher {
            cmd_space: CmdSpace::Custom,
            custom: hotkey,
        };
        let ctrl_alt_k = Hotkey {
            ctrl: true,
            alt: true,
            code: letter('K'),
            ..Hotkey::default()
        };
        assert_eq!(
            resolve(&custom(Some(ctrl_alt_k)), &PowerToys::default()),
            (chord(Mods::CTRL | Mods::ALT, letter('K')), Source::Custom)
        );
        assert_eq!(
            resolve(&custom(None), &PowerToys::default()),
            (SEARCH, Source::Search)
        );
        let shift_only = Hotkey {
            shift: true,
            code: letter('K'),
            ..Hotkey::default()
        };
        assert_eq!(
            shift_only.chord(),
            None,
            "typing a capital K isn't a launcher"
        );
        let modifier = Hotkey {
            ctrl: true,
            code: keys::LSHIFT,
            ..Hotkey::default()
        };
        assert_eq!(modifier.chord(), None);
    }
}
