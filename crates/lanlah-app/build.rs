//! Gives the program for Windows its icon, its version and its manifest.

fn main() -> std::io::Result<()> {
    const ICON: &str = "../../assets/icon/lanlah.ico";
    const MANIFEST: &str = "../../packaging/windows/lanlah.manifest";

    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={ICON}");
    println!("cargo::rerun-if-changed={MANIFEST}");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return Ok(());
    }
    winresource::WindowsResource::new()
        .set_icon(ICON)
        .set_manifest_file(MANIFEST)
        .set("ProductName", "LANlah")
        .set("FileDescription", "LANlah")
        .set("LegalCopyright", "Copyright (c) 2026 Alyaqdhans")
        .compile()
}
