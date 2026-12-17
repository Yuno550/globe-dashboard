//! On Windows: version details (product name, description, version) for
//! northern-lights-whisper.exe, the metadata signing services ask for. Elsewhere: nothing.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set("ProductName", "Northern Lights");
    res.set("FileDescription", "Northern Lights speech helper (Whisper)");
    res.set("CompanyName", "Northern Lights contributors");
    res.set("OriginalFilename", "northern-lights-whisper.exe");
    res.set("InternalName", "northern-lights-whisper");
    if let Err(e) = res.compile() {
        println!("cargo:warning=no Windows version details in the helper: {e}");
    }
}
