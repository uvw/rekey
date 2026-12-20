//! `rekey.exe`: the daemon with no arguments, or the settings window with `settings`.

#![windows_subsystem = "windows"]

mod actions;
mod daemon;
mod focus;
mod hook;
mod lang;
mod log;
mod tray;
mod win;

use crate::log::log;

const USAGE: &str = "usage: rekey [settings | --version]";
const WEBVIEW2_MISSING: &str = "rekey can't open its settings without the Microsoft Edge WebView2 \
Runtime. Download it from:\n\nhttps://developer.microsoft.com/microsoft-edge/webview2/";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => daemon::run(),
        ["settings"] => {
            log::init(rekey_core::ipc::log_file());
            match rekey_settings::run() {
                Ok(()) => 0,
                Err(error) => {
                    log!("error: settings window: {error}");
                    win::show_error(WEBVIEW2_MISSING);
                    1
                }
            }
        }
        ["--version" | "-V"] => {
            win::console::print(&format!("rekey {}", env!("CARGO_PKG_VERSION")));
            0
        }
        _ => {
            win::console::print(USAGE);
            2
        }
    };
    std::process::exit(code);
}
