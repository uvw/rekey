//! Starting Rekey with Windows: a value under the user's `Run` key. A Microsoft Store copy
//! uses its package's startup task instead, since Windows keeps a packaged app's registry
//! writes to itself.

pub mod package;

use std::io;
use std::path::Path;

use rekey_core::ipc;

use crate::registry;
use package::TaskState;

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

/// The Store copy's switch, from its startup task. A task the user or a policy turned off
/// reads as `Disabled`, like a `Run` value Task Manager turned off.
fn task_status(state: Option<TaskState>) -> Status {
    match state {
        Some(state) if state.is_on() => Status::On,
        Some(TaskState::DisabledByUser | TaskState::DisabledByPolicy) => Status::Disabled,
        Some(_) | None => Status::Off,
    }
}

/// The result of asking the startup task to turn on or off, given its state afterwards.
fn task_result(on: bool, state: TaskState) -> io::Result<()> {
    match state {
        TaskState::DisabledByUser if on => Err(io::Error::other(
            "Rekey's startup was turned off in Task Manager. Turn it on there, under Startup apps",
        )),
        TaskState::DisabledByPolicy if on => Err(io::Error::other(
            "your organization's policy keeps Rekey from starting with Windows",
        )),
        TaskState::EnabledByPolicy if !on => Err(io::Error::other(
            "your organization's policy starts Rekey with Windows",
        )),
        _ => Ok(()),
    }
}

/// Reads the `Run` value, Task Manager's marker for it, and where it points, or for a
/// Microsoft Store copy, its startup task.
pub fn status() -> Status {
    if package::is_packaged() {
        return task_status(package::task_state().ok());
    }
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
/// off marker for it, or deletes the `Run` value. A Microsoft Store copy turns its startup
/// task on or off instead.
///
/// # Errors
///
/// When the registry or the startup task refuses the change.
pub fn set_enabled(on: bool) -> io::Result<()> {
    if package::is_packaged() {
        return task_result(on, package::set_task(on)?);
    }
    set_run_value(&ipc::instance(), on)
}

fn set_run_value(instance: &str, on: bool) -> io::Result<()> {
    let name = value_name(instance);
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
    fn the_startup_task_maps_onto_the_switch() {
        assert_eq!(task_status(Some(TaskState::Enabled)), Status::On);
        assert_eq!(task_status(Some(TaskState::EnabledByPolicy)), Status::On);
        assert_eq!(task_status(Some(TaskState::Disabled)), Status::Off);
        assert_eq!(
            task_status(Some(TaskState::DisabledByUser)),
            Status::Disabled
        );
        assert_eq!(
            task_status(Some(TaskState::DisabledByPolicy)),
            Status::Disabled
        );
        assert_eq!(task_status(None), Status::Off);
    }

    #[test]
    fn turning_the_task_on_or_off_reports_what_blocked_it() {
        assert!(task_result(true, TaskState::Enabled).is_ok());
        assert!(task_result(false, TaskState::Disabled).is_ok());
        assert!(task_result(false, TaskState::DisabledByUser).is_ok());
        let user = task_result(true, TaskState::DisabledByUser).unwrap_err();
        assert!(user.to_string().contains("Task Manager"), "{user}");
        assert!(task_result(true, TaskState::DisabledByPolicy).is_err());
        assert!(task_result(false, TaskState::EnabledByPolicy).is_err());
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
