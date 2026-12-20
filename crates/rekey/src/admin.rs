//! `rekey.exe admin-task on|off`: turns the experimental "Run as administrator" startup task
//! on or off. The settings page starts it elevated.

use crate::log::log;
use crate::win;
use rekey_core::ipc;

/// The parsed command line after `admin-task`.
#[derive(Debug, PartialEq, Eq)]
pub struct AdminTask {
    pub on: bool,
    pub instance: Option<String>,
    pub data_dir: Option<String>,
}

/// Parses `on|off [INSTANCE] [--data-dir PATH]`. An elevated process may start with a fresh
/// environment, so the settings page passes a named instance as an argument.
pub fn parse(args: &[&str]) -> Result<AdminTask, String> {
    let (on, rest) = match args.split_first() {
        Some((&"on", rest)) => (true, rest),
        Some((&"off", rest)) => (false, rest),
        _ => return Err("expected on or off".into()),
    };
    let mut task = AdminTask {
        on,
        instance: None,
        data_dir: None,
    };
    let mut rest = rest.iter().peekable();
    if let Some(instance) = rest.next_if(|arg| !arg.starts_with("--")) {
        task.instance = Some((*instance).to_owned());
    }
    while let Some(flag) = rest.next() {
        let value = rest
            .next()
            .map(|value| (*value).to_owned())
            .ok_or_else(|| format!("{flag} needs a value"))?;
        match *flag {
            "--data-dir" => task.data_dir = Some(value),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(task)
}

/// Runs the subcommand and returns the exit code.
pub fn run(args: &[&str]) -> i32 {
    let task = match parse(args) {
        Ok(task) => task,
        Err(error) => {
            win::console::print(&format!("admin-task: {error}"));
            return 2;
        }
    };
    if let Some(dir) = &task.data_dir {
        win::set_env(ipc::DATA_DIR_VAR, dir);
    }
    crate::log::init(crate::settings_log());
    let result = match &task.instance {
        Some(instance) => rekey_settings::autostart::set_admin_task_for(instance, task.on),
        None => rekey_settings::autostart::set_admin_task(task.on),
    };
    match result {
        Ok(()) => {
            log!("admin task turned {}", if task.on { "on" } else { "off" });
            0
        }
        Err(error) => {
            log!("error: admin task: {error}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_on_and_off() {
        assert_eq!(
            parse(&["on"]),
            Ok(AdminTask {
                on: true,
                instance: None,
                data_dir: None
            })
        );
        assert!(!parse(&["off"]).unwrap().on);
    }

    #[test]
    fn parses_the_instance_and_folder() {
        let task = parse(&["off", "settings-dev", "--data-dir", r"C:\t\x"]).unwrap();
        assert_eq!(task.instance.as_deref(), Some("settings-dev"));
        assert_eq!(task.data_dir.as_deref(), Some(r"C:\t\x"));
        assert_eq!(parse(&["on", "--data-dir", "d"]).unwrap().instance, None);
    }

    #[test]
    fn rejects_bad_arguments() {
        assert!(parse(&[]).is_err());
        assert!(parse(&["maybe"]).is_err());
        assert!(parse(&["on", "--data-dir"]).is_err());
        assert!(parse(&["on", "a", "b"]).is_err());
        assert!(parse(&["on", "--force", "x"]).is_err());
    }
}
