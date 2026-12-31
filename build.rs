use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    // installer/build.sh numbers its builds; any other build has the number in Cargo.toml.
    let version = std::env::var("WXDD_VERSION")
        .unwrap_or_else(|_| std::env::var("CARGO_PKG_VERSION").unwrap());
    println!("cargo:rustc-env=WXDD_VERSION={version}");
    println!("cargo:rerun-if-env-changed=WXDD_VERSION");
    // The default manifest declares Windows 10/11 support, without which Windows
    // refuses to create the layered child window the 24H2 desktop needs, and
    // per-monitor DPI awareness.
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_manifest(new_manifest("WX.DynamicDesktop")).expect("embed manifest");
        // The icon and name that the Start menu and the startup list in Task Manager show.
        let number = version.split('.').fold(0, |n, part| n << 16 | part.parse::<u64>().unwrap_or(0)) << 16;
        winresource::WindowsResource::new()
            .set_version_info(winresource::VersionInfo::FILEVERSION, number)
            .set_version_info(winresource::VersionInfo::PRODUCTVERSION, number)
            .set("FileVersion", &version)
            .set("ProductVersion", &version)
            .set_icon("installer/icon.ico")
            .set("ProductName", "WX-DynamicDesktop")
            .set("FileDescription", "WX-DynamicDesktop")
            .compile()
            .expect("embed icon and version");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=installer/icon.ico");
}
