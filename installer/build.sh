#!/bin/bash
# Builds the app and its installer on Linux, and zips the installer:
#   installer/build.sh [folder]
# Needs: apt-get install nsis gcc-mingw-w64-x86-64 zip
set -e
cd "$(dirname "$0")/.."
out=$(mkdir -p "${1:-target/installer}" && cd "${1:-target/installer}" && pwd)
target=x86_64-pc-windows-gnu
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo build --release --target $target
setup=$out/WX-DynamicDesktop-setup.exe
makensis -V2 -WX -DVERSION="$version" -DOUT="$setup" \
    -DEXE="$PWD/target/$target/release/wx-dynamicdesktop.exe" installer/installer.nsi
rm -f "${setup%.exe}.zip"
# Measure.cmd runs the installed app with --measure.
zip -j -q "${setup%.exe}.zip" "$setup" installer/Measure.cmd
ls -l "$setup" "${setup%.exe}.zip"
