//! The config file: which shortcut groups are on, and when games pause rekey.

use serde::{Deserialize, Serialize};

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

/// When a game or a listed app in focus pauses the shortcuts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    /// Off means nothing ever pauses for games or listed apps.
    pub enabled: bool,
    /// Pause for full-screen windows of programs under a game library folder.
    pub pause_in_game_libraries: bool,
    pub pause_in_full_screen: bool,
    /// File names (`cs2.exe`), full paths, or folders (`D:\Games\Emu\`) that pause at any
    /// window size.
    pub programs: Vec<String>,
}

impl Default for Games {
    fn default() -> Self {
        Self {
            enabled: true,
            pause_in_game_libraries: true,
            pause_in_full_screen: false,
            programs: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub groups: Groups,
    pub games: Games,
}

#[derive(Debug, thiserror::Error)]
#[error("the config file isn't valid TOML: {0}")]
pub struct ConfigError(#[from] toml::de::Error);

impl Config {
    /// Parses a config file. Missing keys take their defaults and unknown keys are ignored,
    /// so a file from an older or newer rekey still loads.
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
pub fn is_paused_app(path: &str, full_screen: bool, games: &Games) -> bool {
    if !games.enabled {
        return false;
    }
    let path = normalize(path);
    if games
        .programs
        .iter()
        .any(|program| program_matches(&normalize(program), &path))
    {
        return true;
    }
    // Launchers and tools such as Blender also live in game libraries, so only full-screen
    // windows there count.
    let in_library = GAME_LIBRARIES.iter().any(|dir| path.contains(dir));
    full_screen && (games.pause_in_full_screen || (games.pause_in_game_libraries && in_library))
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
        assert!(config.games.pause_in_game_libraries);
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
        let config = Config::parse("[games]\npause_in_full_screen = true\n").unwrap();
        assert!(config.games.enabled);
        assert!(config.games.pause_in_full_screen);
        assert!(
            Config::default()
                .to_toml()
                .contains("[games]\nenabled = true\n")
        );
    }

    #[test]
    fn game_libraries_pause_only_full_screen_windows() {
        let games = Games::default();
        let steam = r"E:\Steam\steamapps\common\Game\game.exe";
        assert!(is_paused_app(steam, true, &games));
        assert!(!is_paused_app(steam, false, &games), "a launcher or tool");
        assert!(is_paused_app(
            r"C:\Program Files\Epic Games\X\x.exe",
            true,
            &games
        ));
        assert!(is_paused_app(
            "D:/XboxGames/Halo/Content/halo.exe",
            true,
            &games
        ));
        assert!(!is_paused_app(r"C:\Windows\explorer.exe", true, &games));
        let off = Games {
            pause_in_game_libraries: false,
            ..Games::default()
        };
        assert!(!is_paused_app(steam, true, &off));
    }

    #[test]
    fn any_full_screen_window_when_asked() {
        let games = Games {
            pause_in_full_screen: true,
            ..Games::default()
        };
        assert!(is_paused_app(r"C:\Apps\player.exe", true, &games));
        assert!(!is_paused_app(r"C:\Apps\player.exe", false, &games));
    }

    #[test]
    fn listed_programs_pause_at_any_size() {
        let games = Games {
            programs: vec![
                "CS2.exe".into(),
                " valorant.exe ".into(),
                "Ärger.EXE".into(),
                r"D:\Games\Tool\tool.exe".into(),
                "D:/Games/Emu/".into(),
                r"E:\Retro".into(),
            ],
            ..Games::default()
        };
        let paused = |path| is_paused_app(path, false, &games);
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
        let games = Games {
            enabled: false,
            pause_in_full_screen: true,
            programs: vec!["cs2.exe".into()],
            ..Games::default()
        };
        assert!(!is_paused_app(r"D:\Games\cs2.exe", true, &games));
        assert!(!is_paused_app(
            r"E:\Steam\steamapps\common\G\g.exe",
            true,
            &games
        ));
    }
}
