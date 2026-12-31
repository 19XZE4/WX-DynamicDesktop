#!/bin/bash
# Hangs and crashes the app on purpose with Wine, and checks that it recovers or gives up:
# ci/guard-test.sh. Takes about a minute after the build. Needs: apt-get install wine64 xvfb
root=$(cd "$(dirname "$0")/.." && pwd)
if [ -z "$WXDD_XVFB" ]; then
    WXDD_XVFB=1 exec xvfb-run -a -s "-screen 0 800x600x24" "$0"
fi
cd "$root" || exit 1
# A folder of its own, so that the breakable exe never ends up in an installer.
cargo build -q --release --target x86_64-pc-windows-gnu --features force-failures --target-dir target/failing || exit 1
work=$(mktemp -d)
cp target/failing/x86_64-pc-windows-gnu/release/wx-dynamicdesktop.exe "$work/"

wine() {
    env -i HOME="$HOME" PATH=/usr/bin:/bin DISPLAY="$DISPLAY" XAUTHORITY="$XAUTHORITY" WINEPREFIX="$prefix" \
        WINEDEBUG=-all WXDD_TEST=1 WXDD_FAIL="$fail" /usr/lib/wine/wine64 "$@" </dev/null >/dev/null 2>&1
}
server() {
    env -i HOME="$HOME" PATH=/usr/bin:/bin WINEPREFIX="$prefix" wineserver "$1"
}
prefix=$work/first fail= wine cmd /c exit
prefix=$work/first server -w

# name, what fails, seconds to wait, copies running afterwards, words the logs must have
check() {
    name=$1 fail=$2 prefix=$work/$1
    cp -a "$work/first" "$prefix"
    wine "$work/wx-dynamicdesktop.exe" &
    sleep "$3"
    logs=$(cat "$prefix"/drive_c/users/*/AppData/Local/WX-DynamicDesktop/log*.txt 2>/dev/null)
    running=0
    for p in /proc/[0-9]*; do
        # Defunct ones do not have an environment any more.
        cat "$p/environ" 2>/dev/null | tr '\0' '\n' | grep -qx "WINEPREFIX=$prefix" &&
            tr '\0' ' ' <"$p/cmdline" | grep -q '^[^ ]*wx-dynamicdesktop.exe' && running=$((running + 1))
    done
    result=ok
    [ "$running" = "$4" ] || result="FAILED, $running running instead of $4"
    shift 4
    for words; do grep -qF -- "$words" <<<"$logs" || result="FAILED, not in the log: $words"; done
    server -k
    printf '%s: %s\n' "$name" "$result"
    [ "$result" = ok ] || { sed "s/^/    /" <<<"$logs"; return 1; }
}
gave_up="staying closed until the next start"
check fine "none 0" 20 1 "WX-DynamicDesktop" &
check panic "panic 3 once" 20 1 "on purpose" "starting again, time 1" &
check thread "thread 3 once" 20 1 "elsewhere" "starting again, time 1" &
check crash "crash 3 once" 20 1 "CRASH: 0xc0000005" "wx-dynamicdesktop.exe+0x" "starting again, time 1" &
check stack "stack 3 once" 20 1 "CRASH: 0xc00000fd" "starting again, time 1" &
check always "crash 1" 50 0 "starting again, time 4" "$gave_up" &
check close "close 3" 20 0 "closing took too long" &
check hang "hang 3 once" 65 1 "the app hangs, after turn 3" "starting again, time 1" &
failed=0
while [ -n "$(jobs -p)" ]; do wait -n || { [ $? = 127 ] && break; failed=1; }; done
rm -rf "$work"
exit $failed
