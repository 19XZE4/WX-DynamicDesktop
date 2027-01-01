use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    // installer/build.sh numbers its builds; any other build has the number in Cargo.toml.
    let version = std::env::var("WXDD_VERSION")
        .unwrap_or_else(|_| std::env::var("CARGO_PKG_VERSION").unwrap());
    println!("cargo:rustc-env=WXDD_VERSION={version}");
    println!("cargo:rerun-if-env-changed=WXDD_VERSION");
    // Read by src/update.rs.
    println!("cargo:rerun-if-env-changed=WXDD_UPDATES");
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
    // Compiled shaders to put into the app, for src/shaders.rs. None in everyday builds.
    println!("cargo:rerun-if-env-changed=WXDD_SHADERS");
    let shaders = std::env::var("WXDD_SHADERS").map_or(Vec::new(), |file| {
        println!("cargo:rerun-if-changed={file}");
        std::fs::read(&file).expect("read the compiled shaders")
    });
    let out = std::path::Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("shaders.bin");
    std::fs::write(out, shaders).expect("write the compiled shaders");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=installer/icon.ico");
}
