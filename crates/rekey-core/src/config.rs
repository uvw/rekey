//! The config file: which shortcut groups are on, and which apps pause Rekey.

use serde::{Deserialize, Serialize};

use crate::launcher::Launcher;

/// The comment written at the top of the config file.
const HEADER: &str = "# Rekey config. The settings window edits this file too.\n\n";

/// The shortcut groups from the design, each on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Groups {
    pub cmd_as_ctrl: bool,
    pub text_navigation: bool,
    pub apps_windows: bool,
    pub system: bool,
    pub win_key_chord: bool,
    pub typography: bool,
    pub language_switch: bool,
    pub finder_keys: bool,
    pub terminal_copy: bool,
}

impl Default for Groups {
    fn default() -> Self {
        Self {
            cmd_as_ctrl: true,
            text_navigation: true,
            apps_windows: true,
            system: true,
            win_key_chord: true,
            typography: true,
            language_switch: true,
            finder_keys: true,
            terminal_copy: true,
        }
    }
}

/// What pauses the shortcuts: excluded apps, and full-screen games. The aliases load the
/// names a `[games]` table uses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Exclusions {
    /// Off means nothing ever pauses the shortcuts.
    pub enabled: bool,
    /// Pause for full-screen windows of programs under a game library folder.
    #[serde(alias = "pause_in_game_libraries")]
    pub game_libraries: bool,
    /// Pause for any full-screen window.
    #[serde(alias = "pause_in_full_screen")]
    pub full_screen: bool,
    /// File names (`cs2.exe`), full paths, or folders (`D:\Games\Emu\`) that pause at any
    /// window size.
    #[serde(alias = "programs")]
    pub apps: Vec<String>,
}

impl Default for Exclusions {
    fn default() -> Self {
        Self {
            enabled: true,
            game_libraries: true,
            full_screen: false,
            apps: Vec::new(),
        }
    }
}

/// What Rekey does with keys and clicks that other programs send, such as Stream Deck,
/// `AutoHotkey`, and the On-Screen Keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Input {
    /// Remap them like typed keys. Off passes them through unchanged. Software KVMs such as
    /// Mouse Without Borders and Deskflow type a Mac keyboard's keys this way.
    pub remap_other_programs: bool,
}

/// What goes in the log beyond starts, stops, and errors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Logging {
    /// Log what Rekey decides and why, never which keys were pressed.
    pub diagnostics: bool,
}

/// Whether Rekey looks for new releases.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Updates {
    /// Check GitHub once a day. Off leaves only "Check for updates" in settings.
    pub enabled: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// How Rekey's own windows and menus look.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ui {
    /// `system` follows Windows' display language; otherwise a language tag such as `de` or
    /// `pt-BR`.
    pub language: String,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            language: "system".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, from = "RawConfig")]
pub struct Config {
    pub groups: Groups,
    pub exclusions: Exclusions,
    pub launcher: Launcher,
    pub input: Input,
    pub logging: Logging,
    pub updates: Updates,
    pub ui: Ui,
}

/// The file as read, which may name the table `[games]`. A file with both tables, from a
/// hand edit or a half-migrated save, takes `[exclusions]` rather than failing to load.
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawConfig {
    groups: Groups,
    exclusions: Option<Exclusions>,
    games: Option<Exclusions>,
    launcher: Launcher,
    input: Input,
    logging: Logging,
    updates: Updates,
    ui: Ui,
}

impl From<RawConfig> for Config {
    fn from(raw: RawConfig) -> Self {
        Self {
            groups: raw.groups,
            exclusions: raw.exclusions.or(raw.games).unwrap_or_default(),
            launcher: raw.launcher,
            input: raw.input,
            logging: raw.logging,
            updates: raw.updates,
            ui: raw.ui,
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the config file isn't valid TOML: {0}")]
pub struct ConfigError(#[from] toml::de::Error);

impl Config {
    /// Parses a config file. Missing keys take their defaults and unknown keys are ignored,
    /// so a file from an older or newer Rekey still loads.
    ///
    /// # Errors
    /// Returns [`ConfigError`] when the text isn't valid TOML or a value has the wrong type.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        Ok(toml::from_str(text)?)
    }

    /// Writes the config as the file's full text.
    ///
    /// # Panics
    /// Never in practice: every field is a plain TOML value.
    pub fn to_toml(&self) -> String {
        let body = toml::to_string(self).expect("the config always serializes");
        format!("{HEADER}{body}")
    }
}

/// Folder names that hold installed games, matched as whole path components.
const GAME_LIBRARIES: &[&str] = &[
    "\\steamapps\\common\\",
    "\\epic games\\",
    "\\gog games\\",
    "\\xboxgames\\",
];

/// Whether the program at `path` pauses the shortcuts. `full_screen` says whether its window
/// covers its monitor, borderless included.
pub fn is_paused_app(path: &str, full_screen: bool, exclusions: &Exclusions) -> bool {
    if !exclusions.enabled {
        return false;
    }
    let path = normalize(path);
    if exclusions
        .apps
        .iter()
        .any(|program| program_matches(&normalize(program), &path))
    {
        return true;
    }
    // Launchers and tools such as Blender also live in game libraries, so only full-screen
    // windows there count.
    let in_library = GAME_LIBRARIES.iter().any(|dir| path.contains(dir));
    full_screen && (exclusions.full_screen || (exclusions.game_libraries && in_library))
}

/// Lowercase with Unicode rules and backslashes, so paths compare the way Windows does.
fn normalize(path: &str) -> String {
    path.trim()
        .trim_matches('"')
        .replace('/', "\\")
        .to_lowercase()
}

fn program_matches(program: &str, path: &str) -> bool {
    if program.is_empty() {
        return false;
    }
    if !program.contains('\\') {
        return path.rsplit('\\').next() == Some(program);
    }
    let folder = program.trim_end_matches('\\');
    path == program
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('\\'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_round_trips() {
        let config = Config::default();
        assert_eq!(Config::parse(&config.to_toml()).unwrap(), config);
        assert!(
            config
                .to_toml()
                .starts_with("# Rekey config. The settings window edits this file too.\n")
        );
    }

    #[test]
    fn missing_keys_take_defaults() {
        let config = Config::parse("[groups]\ntypography = false\n").unwrap();
        assert!(!config.groups.typography);
        assert!(config.groups.cmd_as_ctrl);
        assert!(config.exclusions.game_libraries);
    }

    #[test]
    fn diagnostics_default_off_and_round_trip() {
        let old = Config::parse("[groups]\ntypography = false\n").unwrap();
        assert!(!old.logging.diagnostics);
        let config = Config {
            logging: Logging { diagnostics: true },
            ..Config::default()
        };
        let text = config.to_toml();
        assert!(text.contains("[logging]\ndiagnostics = true"), "{text}");
        assert_eq!(Config::parse(&text).unwrap(), config);
    }

    #[test]
    fn other_programs_pass_through_by_default_and_round_trip() {
        let old = Config::parse("[groups]\ntypography = false\n").unwrap();
        assert!(!old.input.remap_other_programs);
        let text = Config::default().to_toml();
        assert!(
            text.contains("[input]\nremap_other_programs = false\n"),
            "{text}"
        );
        let config = Config::parse("[input]\nremap_other_programs = true\n").unwrap();
        assert!(config.input.remap_other_programs);
        assert_eq!(Config::parse(&config.to_toml()).unwrap(), config);
    }

    #[test]
    fn updates_default_to_a_daily_check() {
        let old = Config::parse("[groups]\ntypography = false\n").unwrap();
        assert!(old.updates.enabled);
        let text = Config::default().to_toml();
        assert!(text.contains("[updates]\nenabled = true\n"), "{text}");
        let off = Config::parse("[updates]\nenabled = false\nauto_install = true\n").unwrap();
        assert!(!off.updates.enabled);
        assert!(!off.to_toml().contains("auto_install"));
    }

    #[test]
    fn cmd_space_defaults_to_automatic_and_round_trips() {
        use crate::launcher::{CmdSpace, Hotkey};
        let old = Config::parse("[groups]\ntypography = false\n").unwrap();
        assert_eq!(old.launcher.cmd_space, CmdSpace::Auto);
        assert!(
            Config::default()
                .to_toml()
                .contains("[launcher]\ncmd_space = \"auto\"\n")
        );
        let config = Config::parse(
            "[launcher]\ncmd_space = \"custom\"\ncustom = { ctrl = true, alt = true, code = 75 }\n",
        )
        .unwrap();
        assert_eq!(config.launcher.cmd_space, CmdSpace::Custom);
        assert_eq!(
            config.launcher.custom,
            Some(Hotkey {
                ctrl: true,
                alt: true,
                code: 75,
                ..Hotkey::default()
            })
        );
        assert_eq!(Config::parse(&config.to_toml()).unwrap(), config);
    }

    #[test]
    fn language_defaults_to_system_and_round_trips() {
        let old = Config::parse("[groups]\ntypography = false\n").unwrap();
        assert_eq!(old.ui.language, "system");
        let config = Config {
            ui: Ui {
                language: "pt-BR".to_owned(),
            },
            ..Config::default()
        };
        let text = config.to_toml();
        assert!(text.contains("[ui]\nlanguage = \"pt-BR\""), "{text}");
        assert_eq!(Config::parse(&text).unwrap(), config);
    }

    #[test]
    fn empty_file_is_the_default() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let config = Config::parse("future = 1\n[groups]\nnew_group = true\n").unwrap();
        assert_eq!(config, Config::default());
    }

    #[test]
    fn invalid_toml_is_an_error() {
        assert!(Config::parse("[groups\n").is_err());
        assert!(Config::parse("[groups]\ntypography = \"yes\"\n").is_err());
    }

    #[test]
    fn old_games_tables_keep_loading() {
        let config = Config::parse(
            "[games]\nenabled = true\npause_in_game_libraries = false\n\
             pause_in_full_screen = true\nprograms = [\"cs2.exe\"]\n",
        )
        .unwrap();
        assert_eq!(
            config.exclusions,
            Exclusions {
                enabled: true,
                game_libraries: false,
                full_screen: true,
                apps: vec!["cs2.exe".into()],
            }
        );
        let text = config.to_toml();
        assert!(
            text.contains("[exclusions]\nenabled = true\ngame_libraries = false\nfull_screen = true\napps = [\"cs2.exe\"]"),
            "{text}"
        );
        assert!(!text.contains("[games]"), "{text}");
    }

    #[test]
    fn the_new_table_wins_over_an_old_one() {
        let config = Config::parse(
            "[games]\nprograms = [\"old.exe\"]\n\n[exclusions]\napps = [\"new.exe\"]\n",
        )
        .unwrap();
        assert_eq!(config.exclusions.apps, ["new.exe"]);
    }

    #[test]
    fn game_libraries_pause_only_full_screen_windows() {
        let exclusions = Exclusions::default();
        let steam = r"E:\Steam\steamapps\common\Game\game.exe";
        assert!(is_paused_app(steam, true, &exclusions));
        assert!(
            !is_paused_app(steam, false, &exclusions),
            "a launcher or tool"
        );
        assert!(is_paused_app(
            r"C:\Program Files\Epic Games\X\x.exe",
            true,
            &exclusions
        ));
        assert!(is_paused_app(
            "D:/XboxGames/Halo/Content/halo.exe",
            true,
            &exclusions
        ));
        assert!(!is_paused_app(
            r"C:\Windows\explorer.exe",
            true,
            &exclusions
        ));
        let off = Exclusions {
            game_libraries: false,
            ..Exclusions::default()
        };
        assert!(!is_paused_app(steam, true, &off));
    }

    #[test]
    fn any_full_screen_window_when_asked() {
        let exclusions = Exclusions {
            full_screen: true,
            ..Exclusions::default()
        };
        assert!(is_paused_app(r"C:\Apps\player.exe", true, &exclusions));
        assert!(!is_paused_app(r"C:\Apps\player.exe", false, &exclusions));
    }

    #[test]
    fn excluded_apps_pause_at_any_size() {
        let exclusions = Exclusions {
            apps: vec![
                "CS2.exe".into(),
                " valorant.exe ".into(),
                "Ärger.EXE".into(),
                r"D:\Games\Tool\tool.exe".into(),
                "D:/Games/Emu/".into(),
                r"E:\Retro".into(),
            ],
            ..Exclusions::default()
        };
        let paused = |path| is_paused_app(path, false, &exclusions);
        assert!(paused(r"D:\Games\cs2.exe"));
        assert!(paused(r"C:\Riot\VALORANT.EXE"));
        assert!(paused(r"D:\Spiele\ärger.exe"));
        assert!(!paused(r"D:\Games\cs2.exe.bak"));
        assert!(paused("d:/games/tool/TOOL.exe"));
        assert!(
            !paused(r"C:\Games\Tool\tool.exe"),
            "the path names one copy"
        );
        assert!(paused(r"D:\Games\Emu\snes\snes9x.exe"));
        assert!(!paused(r"D:\Games\Emulators\x.exe"));
        assert!(paused(r"E:\Retro\dosbox.exe"));
        assert!(!paused(r"E:\RetroArch\retroarch.exe"));
    }

    #[test]
    fn switched_off_nothing_pauses() {
        let exclusions = Exclusions {
            enabled: false,
            full_screen: true,
            apps: vec!["cs2.exe".into()],
            ..Exclusions::default()
        };
        assert!(!is_paused_app(r"D:\Games\cs2.exe", true, &exclusions));
        assert!(!is_paused_app(
            r"E:\Steam\steamapps\common\G\g.exe",
            true,
            &exclusions
        ));
    }
}
