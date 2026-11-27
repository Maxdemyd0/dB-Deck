//! Embeds the app icon (the same icon.ico the Tauri build uses) and the version info in the exe.

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=../desktop/src-tauri/icons/icon.ico");
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_optional().unwrap();
}
