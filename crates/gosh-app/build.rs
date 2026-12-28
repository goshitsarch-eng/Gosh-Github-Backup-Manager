//! On Windows, embed the application icon and version resources so
//! Explorer/taskbar show the same branding as the Godot exports did.
//! No-op on other platforms.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    // Key on the TARGET OS, not the build host: winresource embeds
    // (and fails) on cross-builds where the host predicate above
    // would silently skip embedding for Windows targets.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../assets/icon.ico");
        resource.set("ProductName", "Gosh GitHub Backup Manager");
        resource.set("FileDescription", "Gosh GitHub Backup Manager");
        resource.set("CompanyName", "Gosh-Its-Arch");
        resource.set(
            "LegalCopyright",
            "Copyright (C) 2024-2026 Gosh-Its-Arch. Licensed under AGPL-3.0.",
        );
        if let Err(error) = resource.compile() {
            println!("cargo:warning=failed to embed Windows resources: {error}");
        }
    }
}
