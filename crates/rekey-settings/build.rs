//! Copies `WebView2Loader.dll` next to the built executables. Windows loads it from the
//! executable's folder, and the settings window can't open without it.

use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("set by Cargo"));
    let dll = manifest.join("../../third_party/webview2/WebView2Loader.dll");
    println!("cargo::rerun-if-changed={}", dll.display());

    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if arch != "x86_64" {
        println!(
            "cargo::warning=only the x64 WebView2Loader.dll is vendored; {arch} builds need their own"
        );
        return;
    }

    // OUT_DIR is target/<profile>/build/<package>-<hash>/out.
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("set by Cargo"));
    let Some(profile) = out.ancestors().nth(3) else {
        return;
    };
    let bytes = std::fs::read(&dll).expect("third_party/webview2/WebView2Loader.dll is missing");
    for dir in [
        profile.to_path_buf(),
        profile.join("deps"),
        profile.join("examples"),
    ] {
        copy(&bytes, &dir.join("WebView2Loader.dll"));
    }
}

fn copy(bytes: &[u8], to: &Path) {
    // A running rekey holds the DLL open, so skip a copy that is already current.
    if std::fs::read(to).is_ok_and(|old| old == bytes) {
        return;
    }
    if let Some(dir) = to.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(error) = std::fs::write(to, bytes) {
        println!(
            "cargo::warning=can't copy WebView2Loader.dll to {}: {error}",
            to.display()
        );
    }
}
