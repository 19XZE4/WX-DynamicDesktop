#![windows_subsystem = "windows"]

// These have no Windows in them, so `cargo test` covers them on any system.
#[cfg_attr(not(windows), allow(dead_code))]
mod astro;
#[cfg_attr(not(windows), allow(dead_code))]
mod between;
#[cfg_attr(not(windows), allow(dead_code))]
mod live;
#[cfg_attr(not(windows), allow(dead_code))]
mod lockscreen;
#[cfg_attr(not(windows), allow(dead_code))]
mod guard;
#[cfg_attr(not(windows), allow(dead_code))]
mod log;
#[cfg_attr(not(windows), allow(dead_code))]
mod motion;
#[cfg_attr(not(windows), allow(dead_code))]
mod rules;
#[cfg_attr(not(windows), allow(dead_code))]
mod settings;
#[cfg_attr(not(windows), allow(dead_code))]
mod sky;
mod span;
#[cfg_attr(not(windows), allow(dead_code))]
mod state;
#[cfg_attr(not(windows), allow(dead_code))]
mod ticks;
#[cfg_attr(not(windows), allow(dead_code))]
mod precipitation;
#[cfg_attr(not(windows), allow(dead_code))]
mod quality;
#[cfg_attr(not(windows), allow(dead_code))]
mod recovery;
#[cfg_attr(not(windows), allow(dead_code))]
mod update;
#[cfg_attr(not(windows), allow(dead_code))]
mod weather;

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod cards;
#[cfg(windows)]
mod city;
#[cfg(windows)]
mod source;
#[cfg(windows)]
mod compat;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod fault;
#[cfg(windows)]
mod measure;
#[cfg(windows)]
mod pace;
#[cfg(windows)]
mod preview;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod shaders;
#[cfg(windows)]
mod shot;
#[cfg(windows)]
mod startup;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod usage;

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--render") => {
            if let Err(error) = shot::run(&args[1..]) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("--preview") => {
            log::init("preview-log.txt");
            preview::run();
        }
        Some("--measure") => {
            log::init("measure-log.txt");
            measure::run(&args[1..]);
        }
        Some("--compile-shaders") => {
            if let Err(error) = shaders::compile_to(args.get(1).map_or("shaders.bin", String::as_str)) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("--restore-lock-screen") => lockscreen::restore_and_exit(),
        _ if !compat::supported() => {}
        _ => app::run(&args),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("WX-DynamicDesktop runs on Windows only.");
}
