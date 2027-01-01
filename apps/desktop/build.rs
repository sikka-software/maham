fn main() {
    println!("cargo:rerun-if-changed=assets/icons/icon.ico");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");

    // Embed icon and version metadata into the Windows executable. The build
    // dependency is always available so cross-compiling to Windows also works.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/icon.ico");
        res.set("ProductName", "Maham");
        res.set(
            "FileDescription",
            "Maham - local-first Markdown task manager",
        );
        res.set("OriginalFilename", "maham.exe");
        res.set("InternalName", "maham");
        res.set("LegalCopyright", "Copyright (c) 2026 Maham contributors");
        if let Ok(version) = std::env::var("CARGO_PKG_VERSION") {
            res.set("FileVersion", &version);
            res.set("ProductVersion", &version);
        }
        res.compile().expect("failed to embed Windows resources");
    }
}
