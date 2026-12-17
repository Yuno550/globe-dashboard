//! On Windows: version details (product name, description, version) for
//! globe-whisper.exe, the metadata signing services ask for. Elsewhere: nothing.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set("ProductName", "Globe Dashboard");
    res.set("FileDescription", "Globe Dashboard speech helper (Whisper)");
    res.set("CompanyName", "Globe Dashboard contributors");
    res.set("OriginalFilename", "globe-whisper.exe");
    res.set("InternalName", "globe-whisper");
    if let Err(e) = res.compile() {
        println!("cargo:warning=no Windows version details in the helper: {e}");
    }
}
