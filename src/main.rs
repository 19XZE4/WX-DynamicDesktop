#![windows_subsystem = "windows"]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod log;
#[cfg(windows)]
mod render;
#[cfg_attr(not(windows), allow(dead_code))]
mod scene;
#[cfg_attr(not(windows), allow(dead_code))]
mod sky;
#[cfg(windows)]
mod tray;

#[cfg(windows)]
fn main() {
    app::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("WX-DynamicDesktop runs on Windows only.");
}
