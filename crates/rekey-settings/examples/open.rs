//! Opens the settings window. Run it as a named instance with a scratch data folder:
//! `REKEY_INSTANCE=settings-dev REKEY_DATA_DIR=<scratch> cargo run -p rekey-settings --example open`.

fn main() {
    if let Err(error) = rekey_settings::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
