fn main() {
    println!("cargo:rerun-if-changed=../app/assets/psb.ico");
    println!("cargo:rerun-if-changed=art.bmp");
    println!("cargo:rerun-if-changed=../target/release/psb.exe");
    let target_windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let host_windows = std::env::var("HOST").is_ok_and(|h| h.contains("windows"));
    if !(target_windows && host_windows) {
        return;
    }
    let version = env!("CARGO_PKG_VERSION");
    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id("../app/assets/psb.ico", "1")
        .set("ProductName", "PS Browser Setup")
        .set("FileDescription", "PS Browser Installer")
        .set("CompanyName", "PS Browser")
        .set("LegalCopyright", "\u{a9} 2026 PS Browser")
        .set("OriginalFilename", "PSBrowser-Setup.exe")
        .set("InternalName", "PSBrowser-Setup")
        .set("ProductVersion", version)
        .set("FileVersion", version);
    res.compile().expect("windows resources");
}
