# How the app fits together

`app.rs` runs one loop, and `guard.rs` starts the app again if that hangs or crashes. For each monitor that is due a frame it builds a `Scene` from the
clock, the place and the weather, and hands it to `render.rs`, which draws it into a window
that `desktop.rs` placed behind the icons.

Every file has one owner, the thread named here.

| Part | Files | Owner |
| --- | --- | --- |
| Skeleton, merging to main | `app.rs` `guard.rs` `compat.rs` `render.rs` `shaders.rs` `between.rs` `cards.rs` `usage.rs` `quality.rs` `recovery.rs` `fault.rs` `measure.rs` `state.rs` `shot.rs` `main.rs` `log.rs` `shaders/common.hlsl` `shaders/compose.hlsl` `ci/` `PARTS.md` `Cargo.toml` | Plan live weather wallpaper app |
| Desktop layer, monitors | `desktop.rs` `span.rs` | Fit the sky to every monitor |
| Sky, sun, moon, stars, preview | `astro.rs` `sky/` `preview.rs` `shaders/sky.hlsl` `shaders/sky_light.hlsl` | Build day and night sky |
| Clouds, weather picker | `shaders/weather.hlsl` `weather.rs` `sky/cloud_colours.rs` `assets/clouds.bin` `tools/cloudbake/` | Build animated clouds, rain and snow |
| Rain, snow, lightning | `shaders/precipitation.hlsl` `precipitation.rs` | Match Apple's rain, snow and lightning |
| Fog, haze, smoke | `shaders/fog.hlsl` `live/air.rs` | Match Apple's fog, haze and smoke |
| Forecast and location | `live/` `source.rs` | Add live local weather |
| Tray, settings, pause rules | `tray.rs` `city.rs` `theme.rs` `settings.rs` `startup.rs` `pace.rs` `rules.rs` `motion.rs` | Build tray menu and settings |
| Lock screen | `lockscreen.rs` | Show the sky on the lock screen |
| Installer, app icon | `installer/` `build.rs` | Build Windows installer |
| Updates | `update.rs` `installer/update-test.sh` `installer/release.sh` | Add automatic app updates |

Keep to your own files. If you need a new field in `state.rs`, a new shader input or another
drawing pass, ask the skeleton's owner: they merge everything. A part may become a folder (`live/mod.rs`) if it needs more files.
Everybody may add features or crates to `Cargo.toml`, a line to `ci/samples.txt`, and an entry
to the weather picker; keep the exe small.

Nick compared two cloud styles and picked the one on main; the second is not merged.
"Compare every scene with Apple's", "Find bugs across the app" and "Trim memory and
graphics use" own no files: they report to the owner, or send a small pull request the owner agrees to.

Rules every part relies on:
- The app starts on Windows 10 version 1607 (build 14393) and newer. Look up any function newer
  than the first Windows 10 in `compat.rs`: importing it stops the app from starting at all.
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
- Clouds are drawn at the monitor's own resolution, four points to a pixel, but only for 8 moments a
  second (`between.rs`), a strip on each frame. Every displayed frame slides each cloud between two
  of those pictures by that cloud's own speed, so movement is as smooth as the monitor allows and
  what is shown is a quarter of a second old. Lightning is added at the end, so it isn't late.
- Whatever moves clouds in `weather.hlsl` must also say how fast, in `WxMoves`, or they blur.
- Fog, shafts of light and far rain are soft, so they are drawn 360 pixels high and enlarged smoothly.
- Everything is worked out in 16 bits a color and rounded once at the end, without dithering. HDR and
  10-bit screens get the finer picture; an 8-bit screen can only show 8 bits.
- `cards.rs` picks the graphics card: the fastest when plugged in, the saving one on battery, unless
  the tray menu says otherwise. That menu only shows on PCs with two cards or more.

- `installer/build.sh` puts compiled shaders into the app. Other builds compile them on their first
  start and keep them in `shaders.bin` next to the log, which renews itself when they change.

- Slow graphics: `quality.rs` watches the graphics time and makes the picture softer in steps,
  aiming for 8% on integrated graphics. A card with its own memory keeps the full look unless
  drawing takes over 20%. `--render out.bmp quality=4` and `--measure quality=4` show a step.

## When the graphics fail

`recovery.rs` decides: try again after 1, 2, 4... seconds, and after three failures in ten minutes
draw in software for an hour. When the app itself crashes or hangs, `guard.rs` starts it again, from
the second time in a row without the graphics card. `starting.txt` does the same for starts that
ended without a trace: the fourth avoids the card. Too little memory means a softer picture, or a sky without clouds for a
minute. `ci/wine-faults.sh` forces each failure (`--features faults`) and prints the logs.
Return errors from Direct3D calls instead of unwrapping them.

## Building and looking at it on Linux

    apt-get install gcc-mingw-w64-x86-64 && rustup target add x86_64-pc-windows-gnu
    cargo build --release --target x86_64-pc-windows-gnu
    cargo test

To draw one frame to a file: `wx-dynamicdesktop.exe --render out.bmp sun=-3 cloud_low=0.6`.
`src/shot.rs` lists the keys.
To draw every line of `ci/samples.txt` to pictures with Wine: `ci/wine-samples.sh [folder]`.
To hang and crash the app on purpose with Wine: `ci/guard-test.sh`.

`installer/build.sh [folder]` builds the app and its installer, and zips the installer.
`installer/wine-test.sh` then installs, upgrades and uninstalls it with Wine. The installer
closes the app through its window classes (`WXDynamicDesktop`, `WXPreview`), knows the startup
entry of `startup.rs`, and the uninstaller deletes `%LOCALAPPDATA%\WX-DynamicDesktop`: tell
its owner if any of those change.

The uninstaller runs `wx-dynamicdesktop.exe --restore-lock-screen` before deleting anything, which
puts the old lock screen picture back. Wine has no lock screen, so `lockscreen.rs` tests its
rules against a stand-in and everything else needs a real PC.

## Releases and updates

`installer/release.sh` publishes what `installer/build.sh` made as a GitHub release. **Every installed copy
then installs it by itself**, so publish only builds of `main` that were checked. `update.rs` looks at
the latest release twice a day, downloads the setup, checks its sum and runs it with `/S` when the
desktop is out of sight: screen off or locked, every monitor covered, or the app just starting.
Copies that the installer didn't put there never update. To take a bad release back, publish a newer
one: the app never goes back a version. `installer/update-test.sh` tries it all with Wine.
A new library needs its line in `installer/licenses.txt`, which the setup installs.

There are no automatic GitHub test runs: Nick does not want to pay for them, so do not add a
workflow. Before pushing, run `cargo test` and the Windows build above. `ci/` holds the
Windows checks, to be run by hand on a Windows PC: `desktop-test.ps1` for the desktop layer,
`samples.ps1` to draw every line of `samples.txt`.
`soak/soak.py --seed 1 --days 1` (Linux) runs the app under Wine through a day in about 36 minutes,
with a stand-in for Explorer that restarts, changes monitors, locks and covers the sky, and
forecasts that fail. The same seed repeats the same events.
`everyday-test.ps1` works the menu, city window and pause rules by keyboard. It switches the
Windows theme and clears this app's settings, so keep it to a spare PC or virtual machine.
