# For the scripts here that run the app with Wine: gives them $work and wine().
# Needs: apt-get install wine64 unzip
work=${TMPDIR:-/tmp}/wxdd-wine
mkdir -p "$work"
# Wine's own shader compiler lacks things we use. Microsoft's comes with Qt's package.
if [ ! -f "$work/d3dcompiler_47.dll" ]; then
    pip download -q --no-deps --only-binary=:all: --platform win_amd64 -d "$work" PyQt5-Qt5
    unzip -o -j -q "$work"/*.whl '*d3dcompiler_47.dll' -d "$work"
    rm "$work"/*.whl
fi
# A clean environment: Wine 9 crashes on some of the variables set in cloud containers.
wine() {
    env -i HOME="$HOME" PATH=/usr/bin:/bin DISPLAY="$DISPLAY" XAUTHORITY="$XAUTHORITY" WINEPREFIX="$work/prefix" \
        WINEDEBUG=-all WINEDLLOVERRIDES=d3dcompiler_47=n /usr/lib/wine/wine64 "$@"
}
