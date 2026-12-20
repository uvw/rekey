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

/// When a game in focus pauses the shortcuts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub pause_in_game_libraries: bool,
    pub pause_in_full_screen: bool,
    /// Program file names, such as `cs2.exe`, compared without case.
    pub programs: Vec<String>,
}

impl Default for Games {
    fn default() -> Self {
        Self {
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

/// Whether the program at `path` counts as a game under `games`.
pub fn is_game_path(path: &str, games: &Games) -> bool {
    let path = path.replace('/', "\\").to_lowercase();
    if games.pause_in_game_libraries && GAME_LIBRARIES.iter().any(|dir| path.contains(dir)) {
        return true;
    }
    let file = path.rsplit('\\').next().unwrap_or(&path);
    games
        .programs
        .iter()
        .any(|program| program.trim().to_lowercase() == file)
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
    fn game_libraries_count_as_games() {
        let games = Games::default();
        assert!(is_game_path(
            r"E:\Steam\steamapps\common\Game\game.exe",
            &games
        ));
        assert!(is_game_path(r"C:\Program Files\Epic Games\X\x.exe", &games));
        assert!(is_game_path("D:/XboxGames/Halo/Content/halo.exe", &games));
        assert!(!is_game_path(r"C:\Windows\explorer.exe", &games));
        let off = Games {
            pause_in_game_libraries: false,
            ..Games::default()
        };
        assert!(!is_game_path(
            r"E:\Steam\steamapps\common\Game\game.exe",
            &off
        ));
    }

    #[test]
    fn listed_programs_count_as_games() {
        let games = Games {
            programs: vec![
                "CS2.exe".into(),
                " valorant.exe ".into(),
                "Ärger.EXE".into(),
            ],
            ..Games::default()
        };
        assert!(is_game_path(r"D:\Games\cs2.exe", &games));
        assert!(is_game_path(r"C:\Riot\VALORANT.EXE", &games));
        assert!(is_game_path(r"D:\Spiele\ärger.exe", &games));
        assert!(!is_game_path(r"D:\Games\cs2.exe.bak", &games));
    }
}
