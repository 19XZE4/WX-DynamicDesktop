#!/bin/bash
# Installs, upgrades and uninstalls with Wine, in a fresh Wine folder: installer/wine-test.sh
# Run installer/build.sh first. Needs: apt-get install wine64 xvfb nsis
# It cannot show the wallpaper or how Windows itself reacts.
cd "$(dirname "$0")/.." || exit 1
if [ -z "$WXDD_XVFB" ]; then WXDD_XVFB=1 exec xvfb-run -a -s "-screen 0 1280x1024x24" "$0" "$@"; fi
work=$(mktemp -d)
exe=$PWD/target/x86_64-pc-windows-gnu/release/wx-dynamicdesktop.exe
wine() {
    env -i HOME="$HOME" PATH=/usr/bin:/bin LC_ALL=C.UTF-8 DISPLAY="$DISPLAY" XAUTHORITY="$XAUTHORITY" \
        WINEPREFIX="$work/prefix" WINEDEBUG=-all WXDD_TEST=1 /usr/lib/wine/wine64 "$@"
}
trap 'env -i HOME="$HOME" WINEPREFIX="$work/prefix" /usr/lib/wine/wineserver64 -k;  wait; rm -rf "$work"' EXIT
failed=0
check() { # what, then a command that should succeed
    local what=$1; shift
    if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; failed=1; fi
}
running() { wine tasklist 2>/dev/null | tr -d '\r' | grep -c '^wx-dynamicdesktop.exe'; }
# Waits up to 10 seconds for this many copies.
copies() { for _ in $(seq 50); do [ "$(running)" = "$1" ] && return; sleep 0.2; done; false; }
value() { wine reg query "$1" /v "${2:-WX-DynamicDesktop}" 2>/dev/null | tr -d '\r' | sed -n 's/^.*REG_[A-Z]* *//p'; }
is() { [ "$1" = "$2" ] || { echo "      got: $1"; false; }; }
setup() { wine "$work/$1.exe" /S; }

mkdir "$work/small"; cp "$exe" "$work/new-app.exe" && printf x >>"$work/new-app.exe"
makensis -V1 -DVERSION=0.0.1 -DOUT="$work/one.exe" -DEXE="$exe" installer/installer.nsi || exit 1
makensis -V1 -DVERSION=0.0.2 -DOUT="$work/two.exe" -DEXE="$work/new-app.exe" installer/installer.nsi || exit 1
wine cmd /c exit
# A user name with a space, an accent and Chinese, by moving this person's folders.
folders='HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders'
odd="$work/prefix/drive_c/users/Zoë 天气"
mkdir -p "$odd/AppData/Local/Temp"
wine reg add "$folders" /v "Local AppData" /t REG_SZ /d 'C:\users\Zoë 天气\AppData\Local' /f >/dev/null
env -i HOME="$HOME" WINEPREFIX="$work/prefix" /usr/lib/wine/wineserver64 -w

run='HKCU\Software\Microsoft\Windows\CurrentVersion\Run'
approved='HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
entry='HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\WX-DynamicDesktop'
local="$odd/AppData/Local"
app=$local/Programs/WX-DynamicDesktop
menu=$(echo "$work"/prefix/drive_c/users/*/AppData/Roaming/Microsoft/Windows/"Start Menu"/Programs | head -1)/WX-DynamicDesktop.lnk
command='"C:\users\Zoë 天气\AppData\Local\Programs\WX-DynamicDesktop\wx-dynamicdesktop.exe"'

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
# reg prints other letters as question marks, so those are left out.
ascii() { LC_ALL=C tr -cd ' -~' | tr -d '? '; }
check "startup entry points at the installed app" is "$(value "$run" | ascii)" "$(echo "$command" | ascii)"
check "still off in Task Manager" is "$(value "$approved")" 030000000000000000000000

check "nothing half done is left" is "$(ls "$app" | tr '\n' ' ')" "uninstall.exe wx-dynamicdesktop.exe "

kill -STOP $(pgrep -f 'WX-DynamicDesktop.wx-dynamicdesktop.exe')
setup one
check "going back to 0.0.1 over a hung app" cmp -s "$exe" "$app/wx-dynamicdesktop.exe"
check "lists version 0.0.1 again" is "$(value "$entry" DisplayVersion)" 0.0.1
check "the wallpaper runs after that" copies 1

if mount -t tmpfs -o size=20m tmpfs "$work/small" 2>/dev/null; then
    # A disk with room for one copy of the app, not two.
    size=$(stat -c %s "$exe")
    cp -r "$app/." "$work/small"; mount -o remount,size=$((size * 3 / 2)) "$work/small"
    mount --bind "$work/small" "$app"
    setup two; code=$?
    check "a full disk is reported" is $code 2
    check "a full disk keeps the old version" cmp -s "$exe" "$app/wx-dynamicdesktop.exe"
    check "a full disk leaves nothing half done" is "$(ls "$app" | wc -l)" 2
    check "a full disk leaves the wallpaper running" copies 1
    umount "$app" "$work/small"
else
    echo "skip  full disk: needs root"
fi

icons='HKCU\Control Panel\NotifyIconSettings'
wine reg add "$icons\1" /v ExecutablePath /d "${command//\"/}" /f >/dev/null
wine reg add "$icons\2" /v ExecutablePath /d 'C:\other.exe' /f >/dev/null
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
check "removes its note about the icon" is "$(value "$icons\1" ExecutablePath)" ""
check "leaves other apps' icons alone" is "$(value "$icons\2" ExecutablePath)" 'C:\other.exe'
exit $failed
