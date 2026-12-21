//! Embeds rekey.exe's icon and manifest, and sets how Windows loads its DLLs.

fn main() {
    println!("cargo::rerun-if-changed=assets/rekey.rc");
    println!("cargo::rerun-if-changed=assets/rekey.ico");
    println!("cargo::rerun-if-changed=assets/rekey.manifest");
    write_version_files();
    embed_resource::compile("assets/rekey.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("couldn't compile assets/rekey.rc");

    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // WebView2Loader.dll loads only when the settings window opens, so the daemon starts
        // without it.
        println!("cargo::rustc-link-arg-bins=/DELAYLOAD:webview2loader.dll");
        println!("cargo::rustc-link-arg-bins=delayimp.lib");
        // Load-time DLLs come only from System32, never from beside the exe.
        println!("cargo::rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
}

/// Writes `version.h` for rekey.rc's version resource, and the manifest with the same
/// version. rc.exe searches `OUT_DIR` for includes and resource files, so rekey.rc names
/// the manifest without a path. rc.exe reads `version.h` in the ANSI code page, so an
/// absolute path there breaks the build under a folder with non-ASCII characters.
fn write_version_files() {
    let var = |name: &str| std::env::var(name).expect("cargo sets the package version");
    let out = std::path::PathBuf::from(var("OUT_DIR"));
    let version = format!(
        "{}.{}.{}.0",
        var("CARGO_PKG_VERSION_MAJOR"),
        var("CARGO_PKG_VERSION_MINOR"),
        var("CARGO_PKG_VERSION_PATCH"),
    );

    let template =
        std::fs::read_to_string("assets/rekey.manifest").expect("couldn't read rekey.manifest");
    assert!(
        template.matches("{version}").count() == 1,
        "rekey.manifest needs exactly one {{version}}"
    );
    // A name unlike the template's, so rc.exe can't pick up the template beside rekey.rc.
    std::fs::write(
        out.join("rekey.versioned.manifest"),
        template.replace("{version}", &version),
    )
    .expect("couldn't write rekey.versioned.manifest");

    let header = format!(
        "#define REKEY_VERSION {commas}\n#define REKEY_VERSION_TEXT \"{text}\"\n",
        commas = version.replace('.', ","),
        text = var("CARGO_PKG_VERSION"),
    );
    std::fs::write(out.join("version.h"), header).expect("couldn't write version.h");
}
