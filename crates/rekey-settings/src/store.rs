//! Reading and writing the config file.

use std::fs;
use std::io;
use std::path::Path;

use rekey_core::Config;

/// Reads the config. A missing file is the default config, as the daemon treats it.
pub fn load(path: &Path) -> Result<Config, String> {
    match fs::read_to_string(path) {
        // Some editors save UTF-8 with a byte order mark, which TOML rejects.
        Ok(text) => Config::parse(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
        Err(error) => Err(format!("can't read {}: {error}", path.display())),
    }
}

/// Writes the whole file through a temporary file, so the daemon never reads half of it.
pub fn save(path: &Path, config: &Config) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("toml.tmp");
    fs::write(&temp, config.to_toml())?;
    fs::rename(&temp, path).inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}

/// Writes the default config when there's no file yet.
pub fn create(path: &Path) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    save(path, &Config::default())
}

#[derive(Debug, PartialEq, Eq)]
pub enum EditError {
    /// The file doesn't parse, so writing it would lose the user's text.
    Invalid(String),
    Rejected(String),
    Io(String),
}

/// Reads the config, applies `change`, and writes it back if anything changed.
pub fn edit(
    path: &Path,
    change: impl FnOnce(&mut Config) -> Result<(), String>,
) -> Result<(), EditError> {
    let old = load(path).map_err(EditError::Invalid)?;
    let mut new = old.clone();
    change(&mut new).map_err(EditError::Rejected)?;
    if new == old && path.exists() {
        return Ok(());
    }
    save(path, &new).map_err(|e| EditError::Io(format!("can't save {}: {e}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir()
            .join("rekey-settings-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("config.toml")
    }

    #[test]
    fn missing_file_is_the_default() {
        let path = scratch("missing");
        assert_eq!(load(&path), Ok(Config::default()));
    }

    #[test]
    fn edit_writes_the_file_and_folder() {
        let path = scratch("edit");
        edit(&path, |config| {
            config.groups.typography = false;
            Ok(())
        })
        .unwrap();
        let config = load(&path).unwrap();
        assert!(!config.groups.typography);
        assert!(!path.with_extension("toml.tmp").exists());
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .starts_with("# rekey config.")
        );
    }

    #[test]
    fn invalid_file_is_left_alone() {
        let path = scratch("invalid");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "[groups\n").unwrap();
        let result = edit(&path, |config| {
            config.groups.system = false;
            Ok(())
        });
        assert!(matches!(result, Err(EditError::Invalid(_))));
        assert_eq!(fs::read_to_string(&path).unwrap(), "[groups\n");
    }

    #[test]
    fn rejected_change_writes_nothing() {
        let path = scratch("rejected");
        let result = edit(&path, |_| Err("no".to_owned()));
        assert_eq!(result, Err(EditError::Rejected("no".to_owned())));
        assert!(!path.exists());
    }

    #[test]
    fn byte_order_mark_is_ignored() {
        let path = scratch("bom");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "\u{feff}[groups]\nsystem = false\n").unwrap();
        assert!(!load(&path).unwrap().groups.system);
    }
}
