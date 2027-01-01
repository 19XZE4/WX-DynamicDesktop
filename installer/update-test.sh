#!/bin/bash
# Lets an installed app find, download and install a newer version with Wine, from a web
# server on this PC: installer/update-test.sh. About two minutes, most of it building.
# Needs: apt-get install wine64 xvfb nsis
cd "$(dirname "$0")/.." || exit 1
if [ -z "$WXDD_XVFB" ]; then WXDD_XVFB=1 exec xvfb-run -a -s "-screen 0 1280x1024x24" "$0" "$@"; fi
work=$(mktemp -d)
port=8399
wine() {
    env -i HOME="$HOME" PATH=/usr/bin:/bin LC_ALL=C.UTF-8 DISPLAY="$DISPLAY" XAUTHORITY="$XAUTHORITY" \
        WINEPREFIX="$work/prefix" WINEDEBUG=-all WXDD_TEST=1 /usr/lib/wine/wine64 "$@"
}
trap 'kill $server; env -i HOME="$HOME" WINEPREFIX="$work/prefix" /usr/lib/wine/wineserver64 -k; wait; rm -rf "$work"' EXIT
failed=0
check() { # what, then a command that should succeed
    local what=$1; shift
    if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; failed=1; fi
}
soon() { for _ in $(seq 100); do "$@" && return; sleep 0.2; done; false; }

# With "faults" it looks 3 seconds after starting.
for n in 1 2; do
    WXDD_VERSION=0.0.$n WXDD_UPDATES=http://127.0.0.1:$port/ \
        cargo build -q --release --target x86_64-pc-windows-gnu --features faults || exit 1
    cp target/x86_64-pc-windows-gnu/release/wx-dynamicdesktop.exe "$work/$n.exe"
    makensis -V1 -DVERSION=0.0.$n -DOUT="$work/setup$n.exe" -DEXE="$work/$n.exe" installer/installer.nsi || exit 1
done
mkdir "$work/web"
cp "$work/setup2.exe" "$work/web/WX-DynamicDesktop-setup.exe"
note() { printf 'version = 0.0.2\nsize = %s\nsha256 = %s\n' "$(stat -c %s "$work/setup2.exe")" "$1" >"$work/web/update.txt"; }
python3 -m http.server -b 127.0.0.1 -d "$work/web" $port 2>"$work/requests" & server=$!

wine cmd /c exit
local=$(echo "$work"/prefix/drive_c/users/*/AppData/Local | tr ' ' '\n' | grep -v Public | head -1)
app=$local/Programs/WX-DynamicDesktop/wx-dynamicdesktop.exe
data=$local/WX-DynamicDesktop
logged() { cat "$data"/log*.txt 2>/dev/null | grep -q "$1"; }
close() { wine taskkill /im wx-dynamicdesktop.exe >/dev/null; soon eval '! pgrep -f "Programs.WX-DynamicDesktop.wx-dynamicdesktop.exe" >/dev/null'; }

mkdir "$work/loose"; cp "$work/1.exe" "$work/loose/wx-dynamicdesktop.exe"
wine "$work/setup1.exe" /S
note "$(printf '0%.0s' $(seq 64))"
wine "$app" &
check "a damaged download is noticed" soon logged "arrived damaged"
check "and not kept" test ! -e "$data/update/update.txt"
close

mkdir -p "$data"; echo "updates = off" >"$data/settings.txt"
note "$(sha256sum "$work/setup2.exe" | cut -d' ' -f1)"
: >"$work/requests"
wine "$app" & sleep 8
check "switched off, it does not look" test ! -s "$work/requests"
close
rm "$data/settings.txt"

wine "$app" &
check "downloads the new version" soon logged "0.0.2 is ready"
check "installs it" soon cmp -s "$work/2.exe" "$app"
check "the new version starts by itself" soon logged "WX-DynamicDesktop 0.0.2 on"
check "and has nothing more to install" soon eval '[ ! -e "$data/update" ]'
close
cat "$data"/log.old.txt "$data"/log.txt | head -40

wine "$work/loose/wx-dynamicdesktop.exe" & sleep 1; : >"$work/requests"; sleep 7
check "a copy that was not installed does not look" test ! -s "$work/requests"
exit $failed
