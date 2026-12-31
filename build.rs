use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    // The default manifest declares Windows 10/11 support, without which Windows
    // refuses to create the layered child window the 24H2 desktop needs, and
    // per-monitor DPI awareness.
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_manifest(new_manifest("WX.DynamicDesktop")).expect("embed manifest");
        // The icon and name that the Start menu and the startup list in Task Manager show.
        winresource::WindowsResource::new()
            .set_icon("installer/icon.ico")
            .set("ProductName", "WX-DynamicDesktop")
            .set("FileDescription", "WX-DynamicDesktop")
            .compile()
            .expect("embed icon and version");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=installer/icon.ico");
}
