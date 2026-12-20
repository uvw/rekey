//! Embeds rekey.exe's icon and manifest.

fn main() {
    println!("cargo::rerun-if-changed=assets/rekey.rc");
    println!("cargo::rerun-if-changed=assets/rekey.ico");
    println!("cargo::rerun-if-changed=assets/rekey.manifest");
    embed_resource::compile("assets/rekey.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("couldn't compile assets/rekey.rc");
}
