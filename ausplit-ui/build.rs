// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-4jjhhd8b7ef2

fn main() {
    if let Err(err) = slint_build::compile("ui/main.slint") {
        eprintln!("Slint build failed: {err}");
        std::process::exit(1);
    }

    #[cfg(windows)]
    embed_windows_resources();
}

#[cfg(windows)]
fn embed_windows_resources() {
    use std::path::Path;

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut res = winresource::WindowsResource::new();
    let icon_path = Path::new("assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if icon_path.exists() {
        res.set_icon("assets/icon.ico");
    } else {
        println!("cargo:warning=assets/icon.ico not found; skipping Windows exe icon embedding");
    }

    let pkg_ver = env!("CARGO_PKG_VERSION");
    res.set("ProductName", "Ausplit");
    res.set("FileDescription", "Ausplit");
    res.set("InternalName", "Ausplit");
    res.set("OriginalFilename", "Ausplit.exe");
    res.set("CompanyName", "Panth Patel");
    res.set("LegalCopyright", "Copyright (c) 2026 Panth Patel");
    res.set("Comments", "https://github.com/panthpatel12/Ausplit");
    res.set("FileVersion", pkg_ver);
    res.set("ProductVersion", pkg_ver);

    if let Err(err) = res.compile() {
        println!("cargo:warning=winresource failed: {err}");
    }
}
