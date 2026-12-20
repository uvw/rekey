//! Starting Rekey with Windows: a value under the user's `Run` key, or, with "Run as
//! administrator" on, a scheduled task that starts it elevated at sign-in.

use std::io;
use std::os::windows::process::CommandExt as _;
use std::path::Path;
use std::process::Command;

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

/// Keeps `schtasks.exe` from flashing a console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn task_name(instance: &str) -> String {
    if instance == "default" {
        "Rekey".to_owned()
    } else {
        format!("Rekey ({instance})")
    }
}

/// The scheduled task's name: `Rekey`, or `Rekey (<instance>)` for a named instance.
pub fn admin_task_name() -> String {
    task_name(&ipc::instance())
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A task that starts `exe` elevated when `user` signs in. Task Scheduler runs tasks at
/// below-normal priority unless told otherwise, and a keyboard hook needs normal.
fn task_xml(exe: &Path, user: &str) -> String {
    let exe = escape_xml(&exe.display().to_string());
    let user = escape_xml(user);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Starts Rekey as administrator when you sign in.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn current_user() -> io::Result<String> {
    let name = std::env::var("USERNAME").map_err(|_| io::Error::other("USERNAME isn't set"))?;
    Ok(match std::env::var("USERDOMAIN") {
        Ok(domain) if !domain.is_empty() => format!("{domain}\\{name}"),
        _ => name,
    })
}

fn schtasks(args: &[&str]) -> io::Result<()> {
    let output = Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(io::Error::other(format!("schtasks {}: {message}", args[0])))
}

/// Whether the "Run as administrator" task exists. It runs `schtasks.exe`, so call it
/// rarely.
pub fn admin_task_enabled() -> bool {
    schtasks(&["/Query", "/TN", &admin_task_name()]).is_ok()
}

/// Creates or deletes the "Run as administrator" task. Creating it needs an elevated
/// process.
///
/// On, the task starts Rekey at sign-in, so the `Run` value goes. Off, the `Run` value comes
/// back, because Rekey was starting with Windows while the task existed.
///
/// # Errors
///
/// When `schtasks.exe` or the registry refuses the change.
pub fn set_admin_task(on: bool) -> io::Result<()> {
    set_admin_task_for(&ipc::instance(), on)
}

/// [`set_admin_task`] for a named instance, for an elevated process that didn't get the
/// caller's environment.
///
/// # Errors
///
/// When `schtasks.exe` or the registry refuses the change.
pub fn set_admin_task_for(instance: &str, on: bool) -> io::Result<()> {
    let name = task_name(instance);
    if on {
        let xml = task_xml(&std::env::current_exe()?, &current_user()?);
        // schtasks reads the file's encoding from its byte order mark.
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
        let file = std::env::temp_dir().join(format!("rekey-task-{}.xml", std::process::id()));
        std::fs::write(&file, bytes)?;
        let path = file.display().to_string();
        let created = schtasks(&["/Create", "/TN", &name, "/XML", &path, "/F"]);
        let _ = std::fs::remove_file(&file);
        created?;
        set_run_value(instance, false)
    } else {
        if let Err(error) = schtasks(&["/Delete", "/TN", &name, "/F"])
            && schtasks(&["/Query", "/TN", &name]).is_ok()
        {
            return Err(error);
        }
        set_run_value(instance, true)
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
    fn task_names_include_the_instance() {
        assert_eq!(task_name("default"), "Rekey");
        assert_eq!(task_name("settings-dev"), "Rekey (settings-dev)");
    }

    #[test]
    fn task_xml_runs_this_exe_elevated_at_sign_in() {
        let xml = task_xml(Path::new(r"C:\R&D\<rekey>\rekey.exe"), r"ZOXT\uvw");
        assert!(xml.contains(r"<Command>C:\R&amp;D\&lt;rekey&gt;\rekey.exe</Command>"));
        assert!(xml.contains(r"<UserId>ZOXT\uvw</UserId>"));
        assert!(xml.contains("<LogonTrigger>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml.contains("<Priority>5</Priority>"));
        assert!(!xml.contains("<Arguments>"));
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
