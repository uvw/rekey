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

    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("set by Cargo"));
    let profile = profile_dir(&out).unwrap_or_else(|| {
        panic!(
            "can't find the profile folder above OUT_DIR {}, so WebView2Loader.dll can't be copied",
            out.display()
        )
    });
    let bytes = std::fs::read(&dll).expect("third_party/webview2/WebView2Loader.dll is missing");
    for dir in [
        profile.to_path_buf(),
        profile.join("deps"),
        profile.join("examples"),
    ] {
        copy(&bytes, &dir.join("WebView2Loader.dll"));
    }
}

/// The folder the executables land in, `<target>[/<triple>]/<profile>`, from `OUT_DIR`:
/// `<profile>/build/<package>-<hash>/out` before Cargo 1.100, and
/// `<profile>/build/<package>/<hash>/out` from it on.
fn profile_dir(out: &Path) -> Option<&Path> {
    let is_build = |dir: &Path| dir.file_name().is_some_and(|name| name == "build");
    let mut up = out.ancestors().skip(2);
    let (two, three, four) = (up.next()?, up.next()?, up.next()?);
    if is_build(two) {
        Some(three)
    } else if is_build(three) {
        Some(four)
    } else {
        None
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_profile_folder_in_both_layouts() {
        let old = Path::new(r"C:\t\debug\build\rekey-settings-0123abcd\out");
        assert_eq!(profile_dir(old), Some(Path::new(r"C:\t\debug")));
        let new =
            Path::new(r"D:\t\x86_64-pc-windows-msvc\release\build\rekey-settings\0123abcd\out");
        assert_eq!(
            profile_dir(new),
            Some(Path::new(r"D:\t\x86_64-pc-windows-msvc\release"))
        );
        assert_eq!(profile_dir(Path::new(r"C:\t\debug\x\y\out")), None);
        assert_eq!(profile_dir(Path::new(r"C:\out")), None);
    }

    /// The profile folder is the nearest one above the test binary that holds Cargo's
    /// `.cargo-lock`, and the settings window needs the DLL there, beside `rekey.exe`.
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn the_dll_is_copied_beside_the_executables() {
        let exe = std::env::current_exe().unwrap();
        let profile = exe
            .ancestors()
            .find(|dir| dir.join(".cargo-lock").is_file())
            .expect("a folder with .cargo-lock above the test binary");
        let dll = profile.join("WebView2Loader.dll");
        assert!(dll.is_file(), "{} is missing", dll.display());
    }
}
