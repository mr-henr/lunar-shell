//! Embeds the application manifest (package identity, DPI awareness,
//! common controls v6) into lunar-ui.exe on Windows targets.

fn main() {
    println!("cargo:rerun-if-changed=res/lunar-ui.rc");
    println!("cargo:rerun-if-changed=res/lunar-ui.exe.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("res/lunar-ui.rc", embed_resource::NONE).manifest_required().unwrap();
    }
}
