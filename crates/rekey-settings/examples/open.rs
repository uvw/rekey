//! Opens the settings window. Run it as a named instance with a scratch data folder:
//! `REKEY_INSTANCE=settings-dev REKEY_DATA_DIR=<scratch> cargo run -p rekey-settings --example open`.
//! `--welcome` shows the first-run banner.

fn main() {
    let welcome = std::env::args().any(|arg| arg == "--welcome");
    if let Err(error) = rekey_settings::run(welcome) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
