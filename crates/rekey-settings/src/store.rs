//! Reading and writing the config file. Edits change only the values that moved, so the
//! user's comments, key order, and keys from a newer Rekey survive.

use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use rekey_core::Config;
use toml_edit::{DocumentMut, Item};

/// The file's text, or `None` when there's no file yet.
fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        // Some editors save UTF-8 with a byte order mark, which TOML rejects.
        Ok(text) => Ok(Some(text.trim_start_matches('\u{feff}').to_owned())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("can't read {}: {error}", path.display())),
    }
}

fn parse(text: Option<&str>) -> Result<Config, String> {
    text.map_or_else(
        || Ok(Config::default()),
        |text| Config::parse(text).map_err(|e| e.to_string()),
    )
}

/// Reads the config. A missing file is the default config, as the daemon treats it.
pub fn load(path: &Path) -> Result<Config, String> {
    parse(read(path)?.as_deref())
}

/// Writes through a flushed temporary file, so the daemon never reads half a file and a power
/// loss can't leave an empty one.
fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("toml.tmp");
    let result = fs::File::create(&temp)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Writes the default config when there's no file yet.
pub fn create(path: &Path) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    write(path, &Config::default().to_toml())
}

#[derive(Debug, PartialEq, Eq)]
pub enum EditError {
    /// The file doesn't parse, so writing it would lose the user's text.
    Invalid(String),
    Rejected(String),
    Io(String),
}

/// Reads the config, applies `change`, and writes back the values that changed.
pub fn edit(
    path: &Path,
    change: impl FnOnce(&mut Config) -> Result<(), String>,
) -> Result<(), EditError> {
    let text = read(path).map_err(EditError::Invalid)?;
    let old = parse(text.as_deref()).map_err(EditError::Invalid)?;
    let mut new = old.clone();
    change(&mut new).map_err(EditError::Rejected)?;
    if new == old && text.is_some() {
        return Ok(());
    }
    let base = text.unwrap_or_else(|| Config::default().to_toml());
    let mut document: DocumentMut = base
        .parse()
        .map_err(|e| EditError::Invalid(format!("{e}")))?;
    update(&mut document, &old, &new);
    write(path, &document.to_string())
        .map_err(|e| EditError::Io(format!("can't save {}: {e}", path.display())))
}

/// Sets each `[section] key` whose value differs between `old` and `new`, keeping the
/// comment that follows the old value on its line.
fn update(document: &mut DocumentMut, old: &Config, new: &Config) {
    let (Ok(old), Ok(new)) = (toml::Table::try_from(old), toml::Table::try_from(new)) else {
        return;
    };
    for (section, values) in &new {
        let Some(values) = values.as_table() else {
            continue;
        };
        if !document.contains_key(section) {
            document.insert(section, toml_edit::table());
        }
        let before = old.get(section).and_then(toml::Value::as_table);
        for (key, value) in values {
            if before.and_then(|table| table.get(key)) == Some(value) {
                continue;
            }
            let Ok(mut value) = value.to_string().parse::<toml_edit::Value>() else {
                continue;
            };
            let slot = &mut document[section.as_str()][key.as_str()];
            if let Some(existing) = slot.as_value() {
                *value.decor_mut() = existing.decor().clone();
            }
            *slot = Item::Value(value);
        }
    }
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
        let header = Config::default().to_toml();
        let header = header.lines().next().unwrap();
        assert!(fs::read_to_string(&path).unwrap().starts_with(header));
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
    fn edits_keep_comments_order_and_unknown_keys() {
        let path = scratch("comments");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = "# my notes\nfuture = 1\n\n[groups]\n# keep this\nsystem = true # trailing\n\
                    typography = true\nnew_group = false\n\n[extra]\nx = \"y\"\n";
        fs::write(&path, text).unwrap();
        edit(&path, |config| {
            config.groups.system = false;
            config.games.programs.push("cs2.exe".into());
            Ok(())
        })
        .unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        let expected = text.replace("system = true # trailing", "system = false # trailing");
        assert!(saved.starts_with(&expected), "{saved}");
        assert!(
            saved.ends_with("[games]\nprograms = [\"cs2.exe\"]\n"),
            "{saved}"
        );
        assert!(!load(&path).unwrap().groups.system);
    }

    #[test]
    fn unchanged_values_leave_the_file_alone() {
        let path = scratch("unchanged");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "[groups]\nsystem=true\n").unwrap();
        edit(&path, |config| {
            config.groups.system = true;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[groups]\nsystem=true\n"
        );
    }

    #[test]
    fn byte_order_mark_is_ignored() {
        let path = scratch("bom");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "\u{feff}[groups]\nsystem = false\n").unwrap();
        assert!(!load(&path).unwrap().groups.system);
    }
}
