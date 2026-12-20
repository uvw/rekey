//! Embeds rekey.exe's icon and manifest, and sets how Windows loads its DLLs.

fn main() {
    println!("cargo::rerun-if-changed=assets/rekey.rc");
    println!("cargo::rerun-if-changed=assets/rekey.ico");
    println!("cargo::rerun-if-changed=assets/rekey.manifest");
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
