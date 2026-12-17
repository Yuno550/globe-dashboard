//! On Windows: puts the app icon and the version details (product name,
//! description, version) into globe-dashboard.exe, so Explorer, the taskbar and
//! the installer show them, and signed files carry the metadata signing services
//! ask for. The icon is drawn by tools/release/make_icon.py. Elsewhere: nothing.
fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/app.ico");
    res.set("ProductName", "Globe Dashboard");
    res.set("FileDescription", "Globe Dashboard");
    res.set("CompanyName", "Globe Dashboard contributors");
    res.set("OriginalFilename", "globe-dashboard.exe");
    res.set("InternalName", "globe-dashboard");
    // A missing resource compiler only costs the icon, never the build.
    if let Err(e) = res.compile() {
        println!("cargo:warning=no Windows icon or version details in the program: {e}");
    }
}
