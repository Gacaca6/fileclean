//! Bakes the app icon and version details into fileclean-gui.exe, so the
//! taskbar, Start menu, Alt+Tab and Explorer show the FileClean icon.

#[path = "src/icon_art.rs"]
mod icon_art;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let ico = out.join("fileclean.ico");
    std::fs::write(&ico, icon_art::ico(&[16, 20, 24, 32, 40, 48, 64, 96, 256]))
        .expect("write fileclean.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico.to_str().expect("OUT_DIR is valid UTF-8"))
        .set("ProductName", "FileClean")
        .set("FileDescription", "FileClean")
        .set("OriginalFilename", "fileclean-gui.exe");
    res.compile().expect("embed the icon resource");
}
