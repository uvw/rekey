//! Starting Rekey with Windows: a value under the user's `Run` key.

use std::io;
use std::path::Path;

use rekey_core::ipc;

use crate::registry;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's Startup apps page keeps its own on/off marker here, under the same value
/// name, and leaves the `Run` value in place.
const APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// Whether Rekey starts with Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    On,
    Off,
    /// The `Run` value is there, but Task Manager's Startup apps page turned it off.
    Disabled,
    /// The `Run` value starts another copy of Rekey, at this path.
    OtherCopy(String),
}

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

/// The program a `Run` command starts: the quoted path, or the text up to the first space.
fn program(command: &str) -> &str {
    let command = command.trim();
    match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => command.split(' ').next().unwrap_or(command),
    }
}

fn same_path(a: &str, b: &Path) -> bool {
    let normalize = |path: &str| path.replace('/', "\\").to_lowercase();
    normalize(a) == normalize(&b.display().to_string())
}

fn evaluate(run: Option<&str>, approved: Option<&[u8]>, exe: &Path) -> Status {
    let Some(run) = run else {
        return Status::Off;
    };
    // An odd first byte (3 or 7) marks the entry as turned off.
    if approved
        .and_then(|bytes| bytes.first())
        .is_some_and(|flag| flag & 1 == 1)
    {
        return Status::Disabled;
    }
    let program = program(run);
    if same_path(program, exe) {
        Status::On
    } else {
        Status::OtherCopy(program.to_owned())
    }
}

/// Reads the `Run` value, Task Manager's marker for it, and where it points.
pub fn status() -> Status {
    let name = value_name(&ipc::instance());
    let run = registry::read_string(RUN_KEY, &name);
    let approved = registry::read_binary(APPROVED_KEY, &name);
    let exe = std::env::current_exe().unwrap_or_default();
    evaluate(run.as_deref(), approved.as_deref(), &exe)
}

/// Whether Rekey starts with Windows, as this copy.
pub fn is_enabled() -> bool {
    status() == Status::On
}

/// Writes the current executable's path as the `Run` value and clears Task Manager's
/// off marker for it, or deletes the `Run` value.
///
/// # Errors
///
/// When the registry refuses the change.
pub fn set_enabled(on: bool) -> io::Result<()> {
    let name = value_name(&ipc::instance());
    if on {
        registry::write_string(RUN_KEY, &name, &command(&std::env::current_exe()?))?;
        registry::delete(APPROVED_KEY, &name)
    } else {
        registry::delete(RUN_KEY, &name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\Rekey\rekey.exe";
    const ENABLED: &[u8] = &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    const DISABLED: &[u8] = &[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];

    #[test]
    fn named_instances_get_their_own_value() {
        assert_eq!(value_name("default"), "rekey");
        assert_eq!(value_name("settings-dev"), "rekey.settings-dev");
    }

    #[test]
    fn command_quotes_the_path() {
        assert_eq!(command(Path::new(EXE)), format!("\"{EXE}\""));
        assert_eq!(program(&command(Path::new(EXE))), EXE);
        assert_eq!(program(r"C:\rekey\rekey.exe --flag"), r"C:\rekey\rekey.exe");
    }

    #[test]
    fn status_reads_the_run_value_and_the_marker() {
        let exe = Path::new(EXE);
        let ours = command(exe);
        assert_eq!(evaluate(None, None, exe), Status::Off);
        assert_eq!(evaluate(None, Some(DISABLED), exe), Status::Off);
        assert_eq!(evaluate(Some(&ours), None, exe), Status::On);
        assert_eq!(evaluate(Some(&ours), Some(ENABLED), exe), Status::On);
        assert_eq!(evaluate(Some(&ours), Some(DISABLED), exe), Status::Disabled);
        assert_eq!(evaluate(Some(&ours.to_uppercase()), None, exe), Status::On);
        assert_eq!(
            evaluate(Some(r#""D:\old\rekey.exe""#), None, exe),
            Status::OtherCopy(r"D:\old\rekey.exe".to_owned())
        );
    }
}
