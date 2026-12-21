//! The `install-test` feature makes a copy trust a throwaway update key and a fake GitHub on
//! 127.0.0.1, so no release may carry it. These tests run cargo against the workspace.

use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn cargo() -> Command {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command
        .current_dir(workspace())
        .env_remove("REKEY_INSTALL_TEST_KEY")
        .env_remove("REKEY_INSTALL_TEST_DATA_DIR")
        .env_remove("REKEY_INSTALL_TEST_INSTANCE");
    command
}

/// No crate turns the feature on by default or for another, so `cargo build --release
/// --locked -p rekey`, the release workflow's build, and every workspace build leave it off.
#[test]
fn no_build_turns_install_test_on_by_default() {
    let output = cargo()
        .args(["tree", "--locked", "--workspace", "--edges", "features"])
        .args(["--prefix", "none", "--format", "{p} {f}"])
        .output()
        .expect("cargo runs");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(text.contains("rekey-update"), "{text}");
    let on: Vec<_> = text
        .lines()
        .filter(|line| line.contains("install-test"))
        .collect();
    assert!(on.is_empty(), "install-test is on: {on:?}");
}

/// A release-profile build that asks for the feature fails to compile.
#[test]
fn a_release_build_refuses_install_test() {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("install-test-guard");
    let output = cargo()
        .args([
            "check",
            "--release",
            "--locked",
            "--quiet",
            "-p",
            "rekey-core",
        ])
        .args(["--features", "install-test", "--target-dir"])
        .arg(&target)
        .env("REKEY_INSTALL_TEST_KEY", "unused.pub")
        .env("REKEY_INSTALL_TEST_DATA_DIR", "unused")
        .env("REKEY_INSTALL_TEST_INSTANCE", "unused")
        .output()
        .expect("cargo runs");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "the release build compiled");
    assert!(
        errors.contains("the install-test feature is for the installer tests' debug builds only"),
        "{errors}"
    );
}
