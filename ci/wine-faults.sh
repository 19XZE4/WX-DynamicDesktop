#!/bin/bash
# Makes the graphics fail in every way src/fault.rs knows, under Wine, and prints the log of
# each run. Stands in for Explorer with ci/fake-desktop.c. Takes about a minute and a half.
# Needs what ci/wine-samples.sh needs, and its first run, which sets up Wine.
root=$(cd "$(dirname "$0")/.." && pwd)
work=${TMPDIR:-/tmp}/wxdd-wine
if [ -z "$WXDD_XVFB" ]; then
    (cd "$root" && cargo build -q --release --target x86_64-pc-windows-gnu --features faults --target-dir target/faults) || exit 1
    x86_64-w64-mingw32-gcc -O1 -o "$work/fake-desktop.exe" "$root/ci/fake-desktop.c" -mwindows || exit 1
    cp "$root/target/faults/x86_64-pc-windows-gnu/release/wx-dynamicdesktop.exe" "$work/faults.exe"
fi
# One screen for each run, so that they can go side by side. Name, starts, faults.
run() {
    name=$1 starts=$2 faults=$3 home=$work/faults/$1
    rm -rf "$home"; mkdir -p "$home"
    wine() {
        env -i HOME="$HOME" PATH=/usr/bin:/bin DISPLAY="$DISPLAY" XAUTHORITY="$XAUTHORITY" WINEPREFIX="$home/prefix" \
            WINEDEBUG=-all WINEDLLOVERRIDES=d3dcompiler_47=n WXDD_TEST="$plain" WXDD_FAULTS="$faults" "$@"
    }
    cp -r "$work/prefix" "$home/prefix"; rm -f "$home"/prefix/drive_c/users/*/AppData/Local/WX-DynamicDesktop/{starting,quality}.txt
    wine /usr/lib/wine/wine64 "$work/fake-desktop.exe" &
    sleep 3
    for ((i = 0; i < starts; i++)); do
        wine timeout $((26 / starts)) /usr/lib/wine/wine64 "$work/faults.exe" >/dev/null 2>&1
    done
    # Copies that the app started itself.
    [ "$name" = trap ] && sleep 20
    cat "$home"/prefix/drive_c/users/*/AppData/Local/WX-DynamicDesktop/log.txt > "$home/log.txt"
    WINEPREFIX="$home/prefix" /usr/lib/wine/wineserver64 -k 2>/dev/null || WINEPREFIX="$home/prefix" wineserver -k
    rm -rf "$home/prefix"
}
if [ -n "$1" ]; then run "$@"; exit; fi
export WXDD_XVFB=1
all=(
    "lost-once 1 lost=20+1"
    "lost-often 1 lost=5+3"
    "always-lost 1 lost=0+99"
    "no-card 1 card=0+99"
    "no-device 1 device=0+3"
    "no-memory 1 memory=0+2"
    "no-clouds 1 clouds=0+1"
    "busy 1 busy=5+30"
    "paced 1 ticks=0+1"
    "refused 1 ticks=0+1,busy=60+200"
    "silent 1 silent=0+1"
    "crash 4 crash=0+1"
    "trap 1 trap=0+1"
)
for line in "${all[@]}"; do
    while [ "$(jobs -rp | wc -l)" -ge 5 ]; do wait -n; done
    # shellcheck disable=SC2086
    xvfb-run -a -s "-screen 0 320x180x24" "$0" $line >/dev/null 2>&1 &
    sleep 1
done
wait
for line in "${all[@]}"; do
    echo "== $line"; cut -c1-170 "$work/faults/${line%% *}/log.txt"
done
