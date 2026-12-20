//! `rekey.exe`: the daemon with no arguments, or the settings window with `settings`.

#![windows_subsystem = "windows"]

mod actions;
mod admin;
mod crash;
mod daemon;
mod focus;
mod hook;
mod lang;
mod log;
mod tray;
mod unelevated;
mod watchdog;
mod win;
mod worker;

use crate::log::log;

const USAGE: &str = "usage: rekey [settings | admin-task on|off [instance] | --version]";
const WEBVIEW2_MISSING: &str = "Rekey can't open its settings without the Microsoft Edge WebView2 \
Runtime. Download it from:\n\nhttps://developer.microsoft.com/microsoft-edge/webview2/";

/// The settings window's log, beside the daemon's, so the two processes never share a file.
fn settings_log() -> std::path::PathBuf {
    rekey_core::ipc::local_dir().join("rekey-settings.log")
}

fn main() {
    win::harden_dll_search();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => daemon::run(),
        ["settings"] => {
            log::init(settings_log());
            crash::install();
            match rekey_settings::run() {
                Ok(()) => 0,
                Err(error) => {
                    log!("error: settings window: {error}");
                    match error {
                        rekey_settings::RunError::WebView2Unavailable(_) => {
                            win::show_error(WEBVIEW2_MISSING);
                        }
                        rekey_settings::RunError::Other(_) => {
                            win::show_error(&format!("Rekey settings couldn't open: {error}"));
                        }
                    }
                    1
                }
            }
        }
        ["admin-task", rest @ ..] => admin::run(rest),
        ["--version" | "-V"] => {
            win::console::print(&format!("rekey {}", env!("CARGO_PKG_VERSION")));
            0
        }
        _ => {
            win::console::print(USAGE);
            2
        }
    };
    log::flush();
    std::process::exit(code);
}
