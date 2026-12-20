//! Opens the settings window. Run it as a named instance with a scratch data folder:
//! `REKEY_INSTANCE=settings-dev REKEY_DATA_DIR=<scratch> cargo run -p rekey-settings --example open`.
//!
//! `open admin-task on|off [instance]` stands in for `rekey.exe admin-task`, which the
//! "Run as administrator" switch launches elevated.

use rekey_settings::autostart;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["admin-task", on @ ("on" | "off")] => {
            autostart::set_admin_task(*on == "on").map_err(|e| e.to_string())
        }
        ["admin-task", on @ ("on" | "off"), instance] => {
            autostart::set_admin_task_for(instance, *on == "on").map_err(|e| e.to_string())
        }
        [] => rekey_settings::run().map_err(|e| e.to_string()),
        _ => Err("usage: open [admin-task on|off [instance]]".to_owned()),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
