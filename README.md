# WX-DynamicDesktop

A live sky behind the Windows desktop icons, following the time and the local weather.
Windows 11, and Windows 10 from version 1607. Tray only.

It draws the sun, moon and stars where they are now, with clouds, rain, snow, lightning, fog
and haze from the live forecast. The place comes from Windows or from a city you pick.
If Windows doesn't say, it is the town your internet address points to: see [Privacy](#privacy). Settings
are in the menu of the tray icon. It moves while the desktop is
clear. With a window open it slows to a stop, and then moves only for as long as the weather takes to change.

To install it, download `WX-DynamicDesktop-setup.exe` from the
[latest release](https://github.com/19XZE4/WX-DynamicDesktop/releases/latest). It keeps itself up to date.
It is not signed, so Windows may ask whether you trust it.

    cargo build --release      on Windows
    installer/build.sh         on Linux, with the installer

PARTS.md says how it fits together and how to test it.
The log for the latest run is `%LOCALAPPDATA%\WX-DynamicDesktop\log.txt`.

## Privacy

- The weather service gets the location, rounded to about 1 km.
- When Windows doesn't give a location, for example because it is turned off, the app asks
  [GeoJS](https://www.geojs.io/), and if that fails [ipwho.is](https://ipwhois.io/), which town your
  internet address is in. Like any website, they see that address. Pick a city in the Location menu and
  neither is asked.

## Credits and license

[Weather data by Open-Meteo.com](https://open-meteo.com/), or from [MET Norway](https://api.met.no/) when
chosen as the source, both under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
The app interpolates it between hours and turns it into a picture.
Towns by [GeoJS](https://www.geojs.io/), which includes GeoLite data created by [MaxMind](https://www.maxmind.com/).

Copyright (c) 2026-2027 Ziobro Industries Corp. All rights reserved: see [LICENSE](LICENSE).
The libraries it uses are in [installer/licenses.txt](installer/licenses.txt).
Not affiliated with Apple or Microsoft.
