//! Copies `WebView2Loader.dll` next to the built executables. Windows loads it from the
//! executable's folder, and the settings window can't open without it.

use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("set by Cargo"));
    let dll = manifest.join("../../third_party/webview2/WebView2Loader.dll");
    println!("cargo::rerun-if-changed={}", dll.display());
    for name in ["CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR"] {
        println!("cargo::rerun-if-env-changed={name}");
    }

    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if arch != "x86_64" {
        println!(
            "cargo::warning=only the x64 WebView2Loader.dll is vendored; {arch} builds need their own"
        );
        return;
    }

    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("set by Cargo"));
    let target = std::env::var("TARGET").expect("set by Cargo");
    let roots = target_dirs(&manifest.join("../.."), |name| std::env::var_os(name));
    let profile = artifact_dir(&out, &target, &roots, locked_now).unwrap_or_else(|| {
        panic!(
            "can't find the folder the executables land in from OUT_DIR {}, so \
             WebView2Loader.dll can't be copied. If build.build-dir is set, set \
             CARGO_TARGET_DIR to the target folder.",
            out.display()
        )
    });
    let bytes = std::fs::read(&dll).expect("third_party/webview2/WebView2Loader.dll is missing");
    for dir in [
        profile.clone(),
        profile.join("deps"),
        profile.join("examples"),
    ] {
        copy(&bytes, &dir.join("WebView2Loader.dll"));
    }
}

/// The places the target folder may be, in order: `CARGO_TARGET_DIR`,
/// `CARGO_BUILD_TARGET_DIR`, and the default `target` at the workspace root. Cargo
/// doesn't tell build scripts where the target folder is, and a `--target-dir` flag or
/// a config file's `build.target-dir` reaches them only through `OUT_DIR`. A relative
/// path is taken from the workspace root.
fn target_dirs(workspace: &Path, var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<PathBuf> {
    ["CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR"]
        .into_iter()
        .filter_map(|name| var(name).filter(|value| !value.is_empty()))
        .map(|value| workspace.join(value))
        .chain([workspace.join("target")])
        .collect()
}

/// The folder the executables land in, `<target>[/<triple>]/<profile>`.
///
/// `OUT_DIR` is `<build>[/<triple>]/<profile>/build/<package>-<hash>/out` before Cargo
/// 1.100, and `.../build/<package>/<hash>/out` from it on. The build folder is the
/// target folder unless `build.build-dir` moves it. The answer is the first candidate,
/// the build folder and then each of `roots`, whose profile folder `is_target`.
fn artifact_dir(
    out: &Path,
    triple: &str,
    roots: &[PathBuf],
    is_target: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let profile = profile_dir(out)?;
    let parent = profile.parent()?;
    let (build_root, rel) = if parent.file_name().is_some_and(|name| name == triple) {
        (
            parent.parent()?,
            Path::new(triple).join(profile.file_name()?),
        )
    } else {
        (parent, PathBuf::from(profile.file_name()?))
    };
    std::iter::once(build_root)
        .chain(roots.iter().map(PathBuf::as_path))
        .map(|root| root.join(&rel))
        .find(|dir| is_target(dir))
}

/// Whether `dir` is the profile folder of the target folder this build writes to. Cargo
/// holds `.cargo-lock` there for the whole build, and keeps none in a separate build
/// folder. A `.cargo-lock` that no build is using is unlocked.
fn locked_now(dir: &Path) -> bool {
    std::fs::File::open(dir.join(".cargo-lock"))
        .is_ok_and(|file| matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

/// The profile folder above `OUT_DIR`, in either layout `artifact_dir` describes.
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
    // A running Rekey holds the DLL open, so skip a copy that is already current.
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

    const TRIPLE: &str = "x86_64-pc-windows-msvc";

    /// Tests can't hold Cargo's lock, so they take the lock file being there.
    fn has_lock(dir: &Path) -> bool {
        dir.join(".cargo-lock").is_file()
    }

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

    #[test]
    fn target_dirs_come_from_the_environment_then_the_default() {
        let workspace = Path::new(r"C:\w");
        let vars = |name: &str| match name {
            "CARGO_TARGET_DIR" => Some(r"D:\t".into()),
            "CARGO_BUILD_TARGET_DIR" => Some("rel".into()),
            _ => None,
        };
        assert_eq!(
            target_dirs(workspace, vars),
            [r"D:\t", r"C:\w\rel", r"C:\w\target"].map(PathBuf::from)
        );
        let empty = |_: &str| Some("".into());
        assert_eq!(
            target_dirs(workspace, empty),
            [PathBuf::from(r"C:\w\target")]
        );
    }

    /// A scratch folder laid out the way Cargo 1.100 lays out a target folder, `t`, and
    /// a separate build folder, `b`, each with the lock file Cargo keeps there.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str, profile: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("rekey-build-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            for (dir, lock) in [("t", ".cargo-lock"), ("b", ".cargo-build-lock")] {
                let dir = root.join(dir).join(profile);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join(lock), "").unwrap();
            }
            Self(root)
        }

        fn out(&self, profile: &str) -> PathBuf {
            self.0
                .join("b")
                .join(profile)
                .join(r"build\rekey-settings\0123abcd\out")
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_separate_build_folder_leads_to_the_target_folder() {
        let scratch = Scratch::new("split", "debug");
        let out = scratch.out("debug");
        let roots = [scratch.0.join("missing"), scratch.0.join("t")];
        assert_eq!(
            artifact_dir(&out, TRIPLE, &roots, has_lock),
            Some(scratch.0.join(r"t\debug"))
        );
    }

    #[test]
    fn a_separate_build_folder_keeps_the_target_triple() {
        let profile = format!(r"{TRIPLE}\release");
        let scratch = Scratch::new("triple", &profile);
        let out = scratch.out(&profile);
        let roots = [scratch.0.join("t")];
        assert_eq!(
            artifact_dir(&out, TRIPLE, &roots, has_lock),
            Some(scratch.0.join("t").join(&profile))
        );
    }

    #[test]
    fn an_unknown_target_folder_finds_nothing() {
        let scratch = Scratch::new("unknown", "debug");
        let out = scratch.out("debug");
        let roots = [scratch.0.join("missing")];
        assert_eq!(artifact_dir(&out, TRIPLE, &roots, has_lock), None);
    }

    /// A target folder another build left behind keeps its `.cargo-lock`, unlocked.
    #[test]
    fn only_a_held_lock_marks_the_target_folder() {
        let scratch = Scratch::new("held", "debug");
        let out = scratch.out("debug");
        let roots = [scratch.0.join("t")];
        let profile = scratch.0.join(r"t\debug");
        assert!(!locked_now(&profile));
        assert_eq!(artifact_dir(&out, TRIPLE, &roots, locked_now), None);

        let lock = std::fs::File::open(profile.join(".cargo-lock")).unwrap();
        lock.lock_shared().unwrap();
        assert!(locked_now(&profile));
        assert_eq!(
            artifact_dir(&out, TRIPLE, &roots, locked_now),
            Some(profile)
        );
    }

    #[test]
    fn a_shared_build_folder_is_the_target_folder() {
        let scratch = Scratch::new("shared", "debug");
        let out = scratch.0.join(r"t\debug\build\rekey-settings\0123abcd\out");
        assert_eq!(
            artifact_dir(&out, TRIPLE, &[], has_lock),
            Some(scratch.0.join(r"t\debug"))
        );
    }

    /// The settings window needs the DLL beside `rekey.exe`, in the profile folder that
    /// holds Cargo's `.cargo-lock`. That's above the test binary, unless a separate build
    /// folder holds the test binary.
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn the_dll_is_copied_beside_the_executables() {
        let exe = std::env::current_exe().unwrap();
        let profile = exe
            .ancestors()
            .find(|dir| has_lock(dir))
            .map(Path::to_path_buf)
            .or_else(|| {
                let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
                let roots = target_dirs(&workspace, |name| std::env::var_os(name));
                artifact_dir(Path::new(env!("OUT_DIR")), TRIPLE, &roots, has_lock)
            })
            .expect("a profile folder with .cargo-lock");
        let dll = profile.join("WebView2Loader.dll");
        assert!(dll.is_file(), "{} is missing", dll.display());
    }
}
