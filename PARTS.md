# How the app fits together

`app.rs` runs one loop. For each monitor that is due a frame it builds a `Scene` from the
clock, the place and the weather, and hands it to `render.rs`, which draws it into a window
that `desktop.rs` placed behind the icons.

| Part | Files | Owner |
| --- | --- | --- |
| Skeleton, desktop layer | `app.rs` `desktop.rs` `render.rs` `shaders.rs` `usage.rs` `measure.rs` `state.rs` `shot.rs` `main.rs` `log.rs` `shaders/common.hlsl` `shaders/compose.hlsl` `ci/` | Stage 1 |
| Sky, sun, moon, stars, preview | `astro.rs` `sky/` `preview.rs` `shaders/sky.hlsl` `shaders/sky_light.hlsl` | Stage 2 |
| Clouds, rain, snow, fog, storms | `shaders/weather.hlsl` `weather.rs` `assets/clouds.bin` `tools/cloudbake/` | Stage 3 |
| Forecast and location | `live/` | Stage 4 |
| Tray, settings, pause rules | `tray.rs` `city.rs` `theme.rs` `settings.rs` `startup.rs` `pace.rs` `rules.rs` | Stage 5 |
| Installer, app icon | `installer/` `build.rs` | Stage 6 |

Keep to your own files. If you need a new field in `state.rs`, a new shader input or another
drawing pass, ask stage 1. A part may become a folder (`live/mod.rs`) if it needs more files.
Everybody may add features or crates to `Cargo.toml`; keep the exe small.

Rules every part relies on:
- Nothing called from the loop may block. Network and location run on their own thread.
- Files marked as free of Windows in `main.rs` must still pass `cargo test` on Linux. Put
  Windows calls in them behind `#[cfg(windows)]`.

## What it costs

The targets are in the build plan. `log.txt` gets a "used over" line one minute after starting
and every ten minutes after that. `wx-dynamicdesktop.exe --measure` fills the screen with one
sky after another for about a minute and opens a table. Only figures from a real PC count:
under Wine there is no graphics card, and the cloud pass looks many times dearer than it is.

- Clouds are drawn, and their texture is in memory, only while `weather::clouds_showing` says
  so. If you change when `clouds()` draws something, change that function too.
- In rain and snow the clouds are redrawn about 15 times a second, not on every frame. In
  thunder, and when they move fast, on every frame.
- Compiled shaders are kept in `shaders.bin` next to the log. It renews itself when they change.

## Building and looking at it on Linux

    apt-get install gcc-mingw-w64-x86-64 && rustup target add x86_64-pc-windows-gnu
    cargo build --release --target x86_64-pc-windows-gnu
    cargo test

To draw one frame to a file: `wx-dynamicdesktop.exe --render out.bmp sun=-3 cloud_low=0.6`.
`src/shot.rs` lists the keys.
To draw every line of `ci/samples.txt` to pictures with Wine: `ci/wine-samples.sh [folder]`.

`installer/build.sh [folder]` builds the app and its installer, and zips the installer.
`installer/wine-test.sh` then installs, upgrades and uninstalls it with Wine. The installer
closes the app through its window classes (`WXDynamicDesktop`, `WXPreview`), knows the startup
entry of `startup.rs`, and the uninstaller deletes `%LOCALAPPDATA%\WX-DynamicDesktop`: tell
stage 6 if any of those change.

There are no automatic GitHub test runs: Nick does not want to pay for them, so do not add a
workflow. Before pushing, run `cargo test` and the Windows build above. `ci/` holds the
Windows checks, to be run by hand on a Windows PC: `desktop-test.ps1` for the desktop layer,
`samples.ps1` to draw every line of `samples.txt`.
`everyday-test.ps1` works the menu, city window and pause rules by keyboard. It switches the
Windows theme and clears this app's settings, so keep it to a spare PC or virtual machine.
