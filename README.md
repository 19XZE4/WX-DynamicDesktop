# WX-DynamicDesktop

A live sky behind the Windows desktop icons, following the time and the local weather.
Windows 10 and 11, tray only.

It draws the sun, moon and stars where they are now, with clouds, rain, snow, lightning, fog
and haze from the live forecast. The place comes from Windows or from a city you pick. Settings
are in the menu of the tray icon. It slows down on battery and stops behind full-screen apps.

    cargo build --release      on Windows
    installer/build.sh         on Linux, with the installer

PARTS.md says how it fits together and how to test it.
The log for the latest run is `%LOCALAPPDATA%\WX-DynamicDesktop\log.txt`.
