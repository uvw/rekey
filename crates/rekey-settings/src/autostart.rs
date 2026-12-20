//! Starting rekey with Windows: a value under the user's `Run` key.

use std::io;
use std::path::Path;

use rekey_core::ipc;

use crate::registry;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// `rekey`, or `rekey.<instance>` for a named instance, so a test copy never touches the
/// user's own entry.
fn value_name(instance: &str) -> String {
    if instance == "default" {
        "rekey".to_owned()
    } else {
        format!("rekey.{instance}")
    }
}

fn command(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

pub fn is_enabled() -> bool {
    registry::exists(RUN_KEY, &value_name(&ipc::instance()))
}

/// Writes the current executable's path as the `Run` value, or deletes the value.
///
/// # Errors
///
/// When the registry refuses the change.
pub fn set_enabled(on: bool) -> io::Result<()> {
    let name = value_name(&ipc::instance());
    if on {
        registry::write_string(RUN_KEY, &name, &command(&std::env::current_exe()?))
    } else {
        registry::delete(RUN_KEY, &name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_instances_get_their_own_value() {
        assert_eq!(value_name("default"), "rekey");
        assert_eq!(value_name("settings-dev"), "rekey.settings-dev");
    }

    #[test]
    fn command_quotes_the_path() {
        let exe = Path::new(r"C:\Program Files\rekey\rekey.exe");
        assert_eq!(command(exe), r#""C:\Program Files\rekey\rekey.exe""#);
    }
}
