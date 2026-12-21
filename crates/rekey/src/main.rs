//! `rekey.exe`: the daemon with no arguments, the settings window with `settings`, or the
//! updater with `update`.

#![windows_subsystem = "windows"]

mod actions;
mod crash;
mod daemon;
mod diag;
mod focus;
mod hook;
mod lang;
mod launcher;
mod log;
mod tray;
mod unelevate;
mod update;
mod watchdog;
mod win;
mod worker;

use crate::log::log;

const USAGE: &str = "usage: rekey [settings | update check|install | --version]";

/// The settings window's log, beside the daemon's, so the two processes never share a file.
fn settings_log() -> std::path::PathBuf {
    rekey_core::ipc::local_dir().join("rekey-settings.log")
}

/// Whether these arguments start the daemon or the settings window, which refuse to run
/// elevated.
fn runs_as_the_user(args: &[&str]) -> bool {
    matches!(args, [] | ["settings"])
        || args == [daemon::RESTARTED_ARG]
        || args == ["settings", daemon::WELCOME_ARG]
}

/// Says why an elevated Rekey won't start. It reads no files: an elevated process that read
/// the user's config, or wrote a log, would act on files any of the user's programs can change.
fn refuse_elevated() {
    let catalog = rekey_settings::i18n::Catalog::new("system");
    win::show_error(&catalog.t("error.runsElevated"));
}

fn main() {
    win::harden_dll_search();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (relaunched, args) = unelevate::strip_marker(&args);
    if runs_as_the_user(args) {
        // Started elevated, such as by a package manager: Explorer starts it again as the
        // desktop's user. A copy Explorer started that is still elevated refuses, so an
        // elevated shell can't start a loop, and so does a copy started while another
        // relaunch is under way, in case Explorer dropped the marker. With UAC off there's no
        // other user to be, and every program the user starts is elevated anyway, so Rekey
        // runs as it is. LocalSystem and service accounts refuse.
        match unelevate::start(unelevate::elevation(), relaunched) {
            unelevate::Start::Run | unelevate::Start::RunElevated => {}
            unelevate::Start::Relaunch => {
                if let Some(guard) = unelevate::RelaunchGuard::claim()
                    && unelevate::relaunch(args)
                {
                    guard.hold();
                    std::process::exit(0);
                }
                refuse_elevated();
                std::process::exit(1);
            }
            unelevate::Start::Refuse => {
                refuse_elevated();
                std::process::exit(1);
            }
        }
    }
    let code = match args {
        [] => daemon::run(false),
        [arg] if *arg == daemon::RESTARTED_ARG => daemon::run(true),
        ["settings", rest @ ..] if rest.is_empty() || rest == [daemon::WELCOME_ARG] => {
            log::init(settings_log());
            crash::install();
            match rekey_settings::run(!rest.is_empty()) {
                Ok(()) => 0,
                Err(error) => {
                    log!("error: settings window: {error}");
                    let catalog = daemon::saved_catalog();
                    let message = match error {
                        rekey_settings::RunError::WebView2Unavailable(_) => {
                            catalog.t("error.webview2Missing")
                        }
                        rekey_settings::RunError::Other(_) => {
                            catalog.format("error.settingsOpen", &[("error", &error.to_string())])
                        }
                    };
                    win::show_error(&message);
                    1
                }
            }
        }
        ["update", rest @ ..] => update::run(rest),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_daemon_and_settings_refuse_elevation() {
        assert!(runs_as_the_user(&[]));
        assert!(runs_as_the_user(&["settings"]));
        assert!(runs_as_the_user(&["settings", daemon::WELCOME_ARG]));
        assert!(runs_as_the_user(&[daemon::RESTARTED_ARG]));
        assert!(
            !runs_as_the_user(&["update", "check"]),
            "the helper refuses on its own"
        );
        assert!(!runs_as_the_user(&["--version"]));
    }
}
