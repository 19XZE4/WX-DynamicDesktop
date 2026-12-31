#!/bin/bash
# Draws every line of ci/samples.txt on Linux with Wine: ci/wine-samples.sh [folder]
# With names after the folder, only those lines. Build for Windows first.
# Needs: apt-get install wine64 xvfb libgl1-mesa-dri imagemagick unzip
set -e
root=$(cd "$(dirname "$0")/.." && pwd)
out=$(mkdir -p "${1:-/tmp/samples}" && cd "${1:-/tmp/samples}" && pwd)
shift || true
. "$root/ci/wine-setup.sh"
cp "$root/target/x86_64-pc-windows-gnu/release/wx-dynamicdesktop.exe" "$work/"

if [ -z "$WXDD_XVFB" ]; then
    WXDD_XVFB=1 exec xvfb-run -a -s "-screen 0 1280x1024x24" "$0" "$out" "$@"
fi
# The first start sets up Wine; after that several can run side by side.
wine cmd /c exit </dev/null
draw() {
    name=$1; shift
    wine "$work/wx-dynamicdesktop.exe" --render "Z:$out/$name.bmp" width=1280 height=720 "$@" </dev/null
    convert "$out/$name.bmp" "$out/$name.png" && rm "$out/$name.bmp"
    echo "$out/$name.png"
}
failed=0
while read -r name keys; do
    [ -n "$name" ] || continue
    if [ $# -gt 0 ] && [[ " $* " != *" $name "* ]]; then continue; fi
    while [ "$(jobs -rp | wc -l)" -ge "$(nproc)" ]; do wait -n || failed=1; done
    # shellcheck disable=SC2086
    draw "$name" $keys &
done < <(grep -v '^#' "$root/ci/samples.txt")
while [ -n "$(jobs -p)" ]; do wait -n || { [ $? = 127 ] && break; failed=1; }; done
exit $failed
