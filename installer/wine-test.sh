#!/bin/bash
# Installs, upgrades and uninstalls with Wine, in a fresh Wine folder: installer/wine-test.sh
# Run installer/build.sh first. Needs: apt-get install wine64 xvfb nsis
# It cannot show the wallpaper or how Windows itself reacts.
cd "$(dirname "$0")/.." || exit 1
if [ -z "$WXDD_XVFB" ]; then WXDD_XVFB=1 exec xvfb-run -a -s "-screen 0 1280x1024x24" "$0" "$@"; fi
work=$(mktemp -d)
exe=$PWD/target/x86_64-pc-windows-gnu/release/wx-dynamicdesktop.exe
wine() {
    env -i HOME="$HOME" PATH=/usr/bin:/bin DISPLAY="$DISPLAY" XAUTHORITY="$XAUTHORITY" \
        WINEPREFIX="$work/prefix" WINEDEBUG=-all WXDD_TEST=1 /usr/lib/wine/wine64 "$@"
}
trap 'env -i HOME="$HOME" WINEPREFIX="$work/prefix" /usr/lib/wine/wineserver64 -k;  wait; rm -rf "$work"' EXIT
failed=0
check() { # what, then a command that should succeed
    local what=$1; shift
    if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; failed=1; fi
}
no() { ! "$@"; }
running() { wine tasklist 2>/dev/null | tr -d '\r' | grep -c '^wx-dynamicdesktop.exe'; }
# Waits up to 10 seconds for this many copies.
copies() { for _ in $(seq 50); do [ "$(running)" = "$1" ] && return; sleep 0.2; done; false; }
value() { wine reg query "$1" /v "${2:-WX-DynamicDesktop}" 2>/dev/null | tr -d '\r' | sed -n 's/^.*REG_[A-Z]* *//p'; }
is() { [ "$1" = "$2" ] || { echo "      got: $1"; false; }; }
setup() { wine "$work/$1.exe" /S; }

cp "$exe" "$work/new-app.exe" && printf x >>"$work/new-app.exe"
makensis -V1 -DVERSION=0.0.1 -DOUT="$work/one.exe" -DEXE="$exe" installer/installer.nsi || exit 1
makensis -V1 -DVERSION=0.0.2 -DOUT="$work/two.exe" -DEXE="$work/new-app.exe" installer/installer.nsi || exit 1
wine cmd /c exit

run='HKCU\Software\Microsoft\Windows\CurrentVersion\Run'
approved='HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
entry='HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\WX-DynamicDesktop'
local=$(echo "$work"/prefix/drive_c/users/*/AppData/Local | tr ' ' '\n' | grep -v Public)
app=$local/Programs/WX-DynamicDesktop
menu=$(dirname "$local")/Roaming/Microsoft/Windows/"Start Menu"/Programs/WX-DynamicDesktop.lnk
command="\"C:\\users\\$(basename "$(dirname "$(dirname "$local")")")\\AppData\\Local\\Programs\\WX-DynamicDesktop\\wx-dynamicdesktop.exe\""

setup one
check "installs the app" cmp -s "$exe" "$app/wx-dynamicdesktop.exe"
check "adds it to the Start menu" test -f "$menu"
check "lists version 0.0.1" is "$(value "$entry" DisplayVersion)" 0.0.1
check "leaves start with Windows off" is "$(value "$run")" ""
check "a silent first install starts nothing" copies 0

wine "$app/wx-dynamicdesktop.exe" & wine "$app/wx-dynamicdesktop.exe" --preview &
check "wallpaper and preview run" copies 2
mkdir -p "$local/WX-DynamicDesktop"; echo "battery = still" >"$local/WX-DynamicDesktop/settings.txt"
wine reg add "$run" /v WX-DynamicDesktop /d '"C:\old\wx-dynamicdesktop.exe"' /f >/dev/null
wine reg add "$approved" /v WX-DynamicDesktop /t REG_BINARY /d 030000000000000000000000 /f >/dev/null
setup two
check "upgrade replaces the running app" cmp -s "$work/new-app.exe" "$app/wx-dynamicdesktop.exe"
check "lists version 0.0.2" is "$(value "$entry" DisplayVersion)" 0.0.2
check "the wallpaper runs again" copies 1
check "keeps the settings" grep -q still "$local/WX-DynamicDesktop/settings.txt"
check "startup entry points at the installed app" is "$(value "$run")" "$command"
check "still off in Task Manager" is "$(value "$approved")" 030000000000000000000000

# Wine has no lock screen, so putting the old picture back fails here.
echo "before = picture" >"$local/WX-DynamicDesktop/lock-screen.txt"
echo beach >"$local/WX-DynamicDesktop/lock-screen-before.img"
wine "$app/uninstall.exe" /S
check "uninstall closes the app" copies 0
gone() { for _ in $(seq 50); do [ -e "$1" ] || return 0; sleep 0.2; done; ls -R "$1"; false; }
check "removes the app's folder" gone "$app"
pictures="$(dirname "$(dirname "$local")")/Pictures"
saved() { for _ in $(seq 50); do grep -qs beach "$pictures/Lock screen before WX-DynamicDesktop.jpg" && return; sleep 0.2; done; ls -la "$pictures"; false; }
check "saves a lock screen picture it cannot put back" saved
check "removes the settings" gone "$local/WX-DynamicDesktop"
check "removes the Start menu entry" gone "$menu"
check "removes the startup entry" is "$(value "$run")$(value "$approved")" ""
check "removes itself from installed apps" is "$(value "$entry" DisplayName)" ""
exit $failed
