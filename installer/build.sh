#!/bin/bash
# Builds the app and its installer on Linux, and zips the installer:
#   installer/build.sh [folder]
# Needs: apt-get install nsis gcc-mingw-w64-x86-64 zip wine64 unzip
set -e
cd "$(dirname "$0")/.."
out=$(mkdir -p "${1:-target/installer}" && cd "${1:-target/installer}" && pwd)
target=x86_64-pc-windows-gnu
# A clone without the whole history would count too few, and installed copies never go back.
[ "$(git rev-parse --is-shallow-repository)" = false ] || { echo "run: git fetch --unshallow"; exit 1; }
# The last number counts the commits, so that setup and the log can tell builds apart.
version=$(sed -n 's/^version = "\([0-9]*\.[0-9]*\)\..*/\1/p' Cargo.toml | head -1).$(git rev-list --count HEAD)
export WXDD_VERSION=$version
# Where installed copies look for newer versions: the files of the latest release on GitHub.
export WXDD_UPDATES=${WXDD_UPDATES-https://github.com/19XZE4/WX-DynamicDesktop/releases/latest/download/}
cargo build --release --target $target
# Again with its shaders compiled, so that it needs no shader compiler on the PC it runs on.
root=$PWD
. ci/wine-setup.sh
rm -f "$out/shaders.bin"
cp "target/$target/release/wx-dynamicdesktop.exe" "$work/"
wine "$work/wx-dynamicdesktop.exe" --compile-shaders "Z:$out/shaders.bin" </dev/null
WXDD_SHADERS=$out/shaders.bin cargo build --release --target $target
rm "$out/shaders.bin"
setup=$out/WX-DynamicDesktop-setup.exe
makensis -V2 -WX -DVERSION="$version" -DOUT="$setup" \
    -DEXE="$PWD/target/$target/release/wx-dynamicdesktop.exe" installer/installer.nsi
# For src/update.rs. It goes into the release together with the setup.
printf 'version = %s\nsize = %s\nsha256 = %s\n' "$version" "$(stat -c %s "$setup")" \
    "$(sha256sum "$setup" | cut -d' ' -f1)" >"$out/update.txt"
rm -f "${setup%.exe}.zip"
# Measure.cmd runs the installed app with --measure.
zip -j -q "${setup%.exe}.zip" "$setup" installer/Measure.cmd
ls -l "$setup" "${setup%.exe}.zip"
