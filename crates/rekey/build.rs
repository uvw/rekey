//! Embeds rekey.exe's icon, so Explorer, the taskbar, and the settings window show it.

fn main() {
    println!("cargo::rerun-if-changed=assets/rekey.rc");
    println!("cargo::rerun-if-changed=assets/rekey.ico");
    embed_resource::compile("assets/rekey.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("couldn't compile assets/rekey.rc");
}
