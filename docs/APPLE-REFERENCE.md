# Apple Weather backgrounds: visual reference

Measurements and notes only: the pictures themselves are Apple's and are not in this repository; the pages they came from are listed below. Collected 31 Dec 2026.

**How to read it.** Files are crops of browser screenshots of published pictures (JPEG, scaled), so treat colours as good to about +/-4 per channel. The five colours are averages at 5 / 25 / 50 / 75 / 95% of the height of the crop, taken in patches free of text and icons. On phones the 50% and 75% patches are the narrow margins beside the panels. The 95% patch may be slightly tinted by the tab bar. Where cloud is present, "cloud dark-light" gives the mean of the darkest and brightest tenth at 25%. Cloud-base heights are read by eye. Clock times come from the picture or are worked out from its hourly row. Uncropped originals are in `raw/`.

Apple draws its clouds at the top because panels fill the rest. The app has no panels, so copying the exact cloud-base height is a choice, not a given.

## Brightness: recordings against stills

Frames of screen recordings, read from a canvas, are darker than what the screen showed: they hold
brightness as television does (BT.709), and nothing turns that back into a screen's (sRGB). The stills
here do not have that. Skies below the clouds, seven heights each, the app fitted to recordings against stills:

| Still | Average miss of 255 before | After `as_on_screen` |
| --- | --- | --- |
| Clear night, iPhone | 16.0 | 1.4 |
| Clear night, Mac | 14.6 | 1.3 |
| Mostly cloudy night, Mac | 14.4 | 1.5 |
| Cloudy night, iPhone | 12.7 | 3.2 |
| Cloudy day, Mac | 13.2 | 0.9 |
| Rain by day, iPhone | 15.4 | 1.4 |
| Snow by day, slide | 20.6 | 8.0 |

The curve is the standard one, with nothing fitted. So: **colours in the code are in the recordings'
brightness**, and the last step of drawing (`as_on_screen` in `shaders/common.hlsl`) converts them.
A colour read from a still or a screenshot must be converted the other way before it goes into the code.
Compare finished pictures of the app with stills, not with frames of recordings.

## The blue sky by the height of the sun

Broken cloud does not change Apple's sky. One iOS 15 recording (youtube K2FORcmweMM, 198 to 243 s) shows clear,
partly cloudy and mostly cloudy at the same moment, and below the clouds they agree within 1 or 2 of 255 from half
the height down. What makes it paler is a lower sun, and in the evening the bottom turns almost to cream. The app
measured on screen, below the clouds, with the sun's height worked out from the place and clock (dates partly guessed):

| Picture | Sun | Average miss of 255 |
| --- | --- | --- |
| Partly cloudy still, iPadOS 16, Raleigh, June | about 75° | 2.8 |
| Mostly cloudy still, iOS 16, June noon | about 60° | 3.4 |
| Mostly cloudy still, iOS 15, Viterbo, September | about 49° | 7.1 (all but the lowest height within 5) |
| Partly cloudy recording, Perisher Valley, winter noon | about 38° | 3.2 |
| Partly cloudy recording, iPad, Scotland, 9:15 | about 30° | 1.6 |
| Mostly sunny recording, Oklahoma, 8 am | about 22° | 2.3 |
| Clear still, Mac, London, January noon | about 17° | 4.8 (14 at the very bottom) |
| Partly cloudy recording, Ontario, 80 minutes before sunset | about 9° | 8.9 |
| Mostly cloudy recording, iPad, Scotland, 69 minutes before sunset | about 8° | 1.2 |

## References

### clear_midday__9to5mac_macos13.png
- Condition: **Clear (labelled Breezy)**. Time: 12:57 local, London, winter: low noon sun. Version: macOS 13
- Source: 9to5Mac, macOS Ventura Weather article (Jan 2023)
- 5/25/50/75/95%: `#2b659e` `#4b7eb0` `#4381be` `#77a4d4` `#a3c3e4`. Dark-light at 25%: `#2564a4`-`#6e97ba`
- LANDSCAPE. Sun is cut by the top edge, with a broad creamy glare, one large faint rainbow halo (radius about 19% of the width) and three filled, pale ghost discs in a line. Sky goes from deep blue to nearly white-blue at the bottom because the sun is low. Very soft wide veils of haze, no hard rays.

### clear_night__9to5mac_macos13.png
- Condition: **Clear**. Time: 04:57, Cupertino. Version: macOS 13
- Source: 9to5Mac, macOS Ventura Weather article (Jan 2023)
- 5/25/50/75/95%: `#0a091e` `#15162e` `#232642` `#2b3453` `#324060`. Dark-light at 25%: `#12132b`-`#1a1c32`
- LANDSCAPE. Near-black violet at the top, going through indigo to slate blue at the bottom. Stars are small, soft and differ a lot in brightness; a few are warm. They are thickest in the top half and thin out downwards.

### mostly_cloudy_night__9to5mac_macos13.png
- Condition: **Mostly cloudy**. Time: 23:57, Melbourne. Version: macOS 13
- Source: 9to5Mac, macOS Ventura Weather article (Jan 2023)
- 5/25/50/75/95%: `#343651` `#242540` `#232642` `#293451` `#2f415e`. Dark-light at 25%: `#14142a`-`#3b3d5b`
- LANDSCAPE. Clouds are violet-grey (lit parts #414461) on a violet-black sky, never neutral grey. One broad bank whose ragged base sits at about 25-30% of the height; stars show below it. Low contrast, soft edges.

### overcast_day__9to5mac_macos13.png
- Condition: **Cloudy**. Time: Late morning, London. Version: macOS 13
- Source: 9to5Mac, macOS Ventura Weather article (Jan 2023)
- 5/25/50/75/95%: `#717b89` `#727c8a` `#5b6774` `#58626e` `#535e6a`. Dark-light at 25%: `#5b6474`-`#8d97a4`
- LANDSCAPE. Many overlapping lumps with readable edges in a neutral, slightly green slate, not lavender. Lit tops reach only #8e9fa4. Cloud detail fades into flat slate at about 33-36% of the height. Small source picture.

### partly_cloudy_day__macrumors_ipados16.png
- Condition: **Partly cloudy**. Time: 14:11, June, Raleigh. Version: iPadOS 16
- Source: MacRumors, "Everything New in the iOS 16 Weather App"
- 5/25/50/75/95%: `#9caec7` `#7799be` `#3378bb` `#498ccf` `#589cde`. Dark-light at 25%: `#3f74aa`-`#bbc7dc`
- LANDSCAPE, the best cloud reference. Three or four LARGE cumulus masses hang from the top edge, with crisp cauliflower outlines. They are mostly lilac-grey with only the lower and side rims brighter; the brightest tenth is just #bcc7da. Bases end at about 33% of the height, with thin streaks behind and one rainbow arc crossing the gap.

### mostly_sunny_morning__appstore_ipad.png
- Condition: **Mostly sunny**. Time: 9:41. Version: current
- Source: Apple App Store listing for Weather, as shown on 31 Dec 2026 (iOS version not stated)
- 5/25/50/75/95%: `#155695` `#487aac` `#4781ba` `#5e95cd` `#74a8df`. Dark-light at 25%: `#2564a4`-`#7496b8`
- LANDSCAPE. Same sun recipe as the Mac picture, with sparse, feathery cirrus strokes in the top quarter only, at low opacity. The lower halo arc is the visible part; the upper part is lost.

### mostly_sunny_morning__appstore_iphone.png
- Condition: **Mostly sunny**. Time: 9:41. Version: current
- Source: Apple App Store listing for Weather, as shown on 31 Dec 2026 (iOS version not stated)
- 5/25/50/75/95%: `#4577a6` `#5885b1` `#4981bb` `#6498d0` `#79aadf`. Dark-light at 25%: `#386fa8`-`#7897b7`
- Same scene on a phone: sun top left, halo and cirrus. The colours agree with the iPad picture.

### mostly_sunny_late__macrumors_ios16.png
- Condition: **Mostly sunny**. Time: 18:01, August, Raleigh. Version: iOS 16
- Source: MacRumors, "Everything New in the iOS 16 Weather App" (lock screen)
- 5/25/50/75/95%: `#46729f` `#4a7daa` `#4780b8` `#6f9fcf` `#96bce4`. Dark-light at 25%: `#2b66a1`-`#6f9bbb`
- Best clean gradient: almost no text below 35%. Sun top right with small, short spikes and a warm grey scatter around it. Wispy cirrus near the top; the lower 60% is a plain, smooth gradient.

### clear_afternoon__macrumors_ios15.png
- Condition: **Sunny**. Time: 17:41, Sunnyvale. Version: iOS 15
- Source: MacRumors, "Everything New in the iOS 15 Weather App"
- 5/25/50/75/95%: `#7392b3` `#5882ae` `#4b82bb` `#679bd0` `#649bd4`. Dark-light at 25%: `#326da6`-`#7f99b6`
- Sun top right with a white core and about eight short soft spikes. Warm grey-beige scatter dulls the blue around it. The lower half is a plain gradient.

### clear_late_afternoon__macrumors_ios15.png
- Condition: **Sunny**. Time: 17:45, San Diego. Version: iOS 15
- Source: MacRumors, "Everything New in the iOS 15 Weather App"
- 5/25/50/75/95%: `#688aae` `#5a84af` `#4a84bc` `#71a1d1` `#75a1d0`. Dark-light at 25%: `#306ba6`-`#829db9`
- As above; the bottom is slightly paler and less saturated.

### clear_night__macrumors_ios15.png
- Condition: **Clear**. Time: About 01:41, London. Version: iOS 15
- Source: MacRumors, "Everything New in the iOS 15 Weather App"
- 5/25/50/75/95%: `#0b0c20` `#181930` `#242742` `#2b3553` `#304265`. Dark-light at 25%: `#12132b`-`#22243a`
- Same palette as the Mac night. Star sizes are mixed, with a handful clearly brighter.

### mostly_cloudy_day__macrumors_ios16.png
- Condition: **Mostly cloudy**. Time: 12:10, June, probably UK or Ireland (sunset 22:01). Version: iOS 16
- Source: MacRumors how-to, dynamic weather lock screen (iOS 16)
- 5/25/50/75/95%: `#a4afc3` `#a4b2cb` `#3d7dbb` `#5292cf` `#61a1df`. Dark-light at 25%: `#8297b6`-`#dfe9f7`
- Best view of the empty lower part. A soft grey-white bank with bright patches (#dfe9f7) covers the top; its base is at about 33-38%. Below it are plain blue and very faint, wide light shafts that fan downwards and fade by 60%.

### mostly_cloudy_day__macstories_ios15.png
- Condition: **Mostly cloudy**. Time: 12:26, Viterbo. Version: iOS 15
- Source: MacStories, iOS and iPadOS 15 review, page 18
- 5/25/50/75/95%: `#b2bdd1` `#bec9db` `#3b7bb9` `#5291ce` `#4791da`. Dark-light at 25%: `#b9c4d8`-`#c5cfe2`
- Bright lilac-grey bank in the top third, then plain saturated blue. The 5% and 25% values are the cloud; a panel covers most of the middle.

### partly_cloudy_sunset__macstories_ios15.png
- Condition: **Partly cloudy**. Time: About 18:22, Perth, near sunset. Version: iOS 15
- Source: MacStories, iOS and iPadOS 15 review, page 18
- 5/25/50/75/95%: `#82778e` `#8180a0` `#7381af` `#a18f9e` `#ba856e`. Dark-light at 25%: `#495f91`-`#b9a3b5`
- Best evening cloud. Large, crisp, puffy pink masses (light side #b9a3b5 on average, pinker at the rims) with mauve-grey shade, against a clean cobalt gap. Base at about 36%. The sky then goes periwinkle, dusty mauve and copper at the very bottom.

### partly_cloudy_dusk__macrumorsforum_wwdc21.png
- Condition: **Partly cloudy**. Time: 21:41, London, June dusk. Version: iOS 15 preview
- Source: Apple WWDC21 slide, seen in a MacRumors forum post ("Apple's attention to detail: the Weather app")
- 5/25/50/75/95%: `#71627e` `#a6828e` `#54567c` `#75687c` `#8a6769`. Dark-light at 25%: `#82687b`-`#bd94a0`
- Salmon-pink cloud over deep violet-blue; the base ends at about 36% and is ragged. The sky below is violet at half height, turning brown-rose at the bottom.

### mostly_cloudy_dusk__macrumors_ios15.png
- Condition: **Mostly cloudy**. Time: About 20:41, Raleigh, after sunset. Version: iOS 15
- Source: MacRumors, "Everything New in the iOS 15 Weather App"
- 5/25/50/75/95%: `#937784` `#756a84` `#5e5f85` `#857581` `#9d766b`. Dark-light at 25%: `#4a5076`-`#a58892`
- Flatter, greyer pink than the partly cloudy ones, with few dark holes. Violet band at half height, warm clay at the bottom.

### partly_cloudy_dawn__macstories_ios15.png
- Condition: **Partly cloudy**. Time: 05:22, sunrise 06:33, Chicago. Version: iOS 15
- Source: MacStories, iOS and iPadOS 15 review, page 18
- 5/25/50/75/95%: `#565076` `#5d5884` `#293251` `#484467` `#5c4d78`. Dark-light at 25%: `#232c4a`-`#766c9d`
- Purple clouds on navy with stars showing in the gaps and below. The bottom is a muted aubergine, not pink. Base at about 37%.

### overcast_night__macstories_ios15.png
- Condition: **Cloudy (thunderstorm advisory, but no storm drawn)**. Time: 19:22, Tokyo. Version: iOS 15
- Source: MacStories, iOS and iPadOS 15 review, page 18
- 5/25/50/75/95%: `#2a303c` `#303642` `#1d242e` `#1e2430` `#242c3f`. Dark-light at 25%: `#252b37`-`#393f4b`
- Charcoal with a trace of blue. Cloud lumps stay readable (dark #222834, light #393f4b). Plain and very dark from about 35% down.

### rain_day__macstories_ios15.png
- Condition: **Rain**. Time: 12:22, Rome. Version: iOS 15
- Source: MacStories, iOS and iPadOS 15 review, page 18
- 5/25/50/75/95%: `#909cac` `#8592a2` `#64758a` `#536476` `#3f5065`. Dark-light at 25%: `#788598`-`#929fad`
- Light grey-blue cloud bank, then a steady fall to steel blue. Drops are short, pale and wedge-shaped, at mixed depths. Note that the middle stays fairly light (#64758a).

### rain_day_closeup__macrumors_ios16.png
- Condition: **Rain**. Time: 12:09, June, probably UK or Ireland. Version: iOS 16
- Source: MacRumors how-to, dynamic weather lock screen (iOS 16)
- 5/25/50/75/95%: `#7a8a9f` `#919fb4` `#728297` `#657789` `#647688`. Dark-light at 25%: `#6e7e92`-`#b1bcd1`
- TOP HALF OF THE SCREEN ONLY, enlarged, so its percentages are of that part. Torn cloud with bright patches (#b1bcd1). Faint, wide vertical shafts of light in the rain below. Each drop has a bright blunt lower end and a tail that fades to nothing.

### rain_night__idropnews_ios15.png
- Condition: **Rain**. Time: 05:53 on the clock is recording time; night or pre-dawn, York. Version: iOS 15
- Source: iDrop News, 5 new iOS 15 Weather changes
- 5/25/50/75/95%: `#3a3f50` `#43495c` `#243142` `#253043` `#283047`. Dark-light at 25%: `#2d3447`-`#595f71`
- TOP PART OF THE SCREEN ONLY. Best rain reference. Clouds are purple-grey (#595f71) and the open sky below is teal-navy (#243142). Drops are about 0.5-0.8% of the phone width wide and 1.5-6% long, with a blunt lower end and pointed top. They are dense and faint, with a few big near ones. Small round splash dots where they land.

### heavy_rain_night__macrumorsforum_wwdc21.png
- Condition: **Heavy rain**. Time: 22:41, Paris. Version: iOS 15 preview
- Source: Apple WWDC21 slide, seen in a MacRumors forum post ("Apple's attention to detail: the Weather app")
- 5/25/50/75/95%: `#495060` `#454d5b` `#2e303d` `#30323d` `#333947`. Dark-light at 25%: `#383f4c`-`#535a6a`
- Neutral charcoal, less blue than ordinary rain at night. Cloud lumps have low contrast. Drops are barely visible at this size, with small splashes on the panel edge.

### snow_day__macrumorsforum_wwdc21.png
- Condition: **Snow**. Time: 9:41, Bariloche. Version: iOS 15 preview
- Source: Apple WWDC21 slide, seen in a MacRumors forum post ("Apple's attention to detail: the Weather app")
- 5/25/50/75/95%: `#b8cae9` `#9aaac9` `#7487a5` `#6e84a3` `#587297`. Dark-light at 25%: `#8b9ebe`-`#a8b7d4`
- Bright and airy: periwinkle-white cloud on top (light #cbddfd), soft blue-grey below. Few hard cloud edges. Flakes are soft discs at varied sizes and opacity, more transparent than white. They collect on the panel edge.

### smoke_day__idropnews_ios15.png
- Condition: **Smoke**. Time: Day, Las Vegas. Version: iOS 15
- Source: iDrop News, 5 new iOS 15 Weather changes
- 5/25/50/75/95%: `#d0c7c0` `#c4bfbe` `#bebbbc` `#b0aeb2` `#b1afb2`. Dark-light at 25%: `#b4b6be`-`#ddcbbe`
- TOP PART OF THE SCREEN ONLY. No sun disc at all: just a broad peach glow at the top edge, fading into warm grey. The far side leans blue-grey. Blotches are very soft and very low in contrast, with no cloud outlines.

### list_strips__appstore_iphone.png (colour check only)
- Source: Apple App Store listing for Weather, as shown on 31 Dec 2026 (iOS version not stated). City-list strips, not full skies.
- Mean colour, and dark-light: partly cloudy 17:41 `#a1adc2` (`#839ab3`-`#afb8cd`); cloudy 18:41 `#96a2b2` (`#919dad`-`#9ca9b7`); cloudy 12:41 `#979ea8` (`#7b848e`-`#afb3bd`); mostly cloudy 12:41 `#89abbd` (`#73a1bb`-`#b0bfc7`); clear 00:41 `#24253f`.
- Midday "cloudy" is lighter here than in the 2023 Mac picture, so overcast has a range: aim between them. The hue is neutral grey in both.

## What the pages say about motion

- MacStories (iOS 15): rain droplets bounce off the top of the forecast panel as if it were a windowsill; snow builds up on it until it slides off the edges; night stars glow more strongly than before, on a more realistic dark blue.
- MacRumors forum (Jun 2021): snow and rain hit the top of the info box as if it were solid. On an iPhone 6s the rain just falls behind the boxes.
- 9to5Mac (macOS 13): rolling clouds, flashes of thunder, falling snow.
- MacRumors, 9to5Mac and Android Police: "thousands" of variations from sun position, clouds and precipitation; backgrounds change through the day and night.
- An App Store review says lightning flashes seem to come from beneath the screen. That is one user's impression.
- PhoneArena: pollution is shown as smog in the animation.
- No page gives speeds, and I watched no video, so there is **no measured motion reference**.

## Pages used

- https://www.macrumors.com/guide/ios-15-weather-app/
- https://www.macrumors.com/how-to/set-dynamic-weather-lock-screen-wallpaper/
- https://www.macrumors.com/guide/ios-16-weather/
- https://forums.macrumors.com/threads/apples-attention-to-detail-the-weather-app.2299694/
- https://www.macstories.net/stories/ios-and-ipados-15-the-macstories-review/18/
- https://9to5mac.com/2023/01/08/macos-ventura-weather-app/
- https://www.idropnews.com/news/the-new-weather-app-has-major-improvements-you-probably-dont-know-about/169025/6
- https://apps.apple.com/us/app/weather/id1069513131
- Text only: https://www.androidpolice.com/2021/06/07/revamped-ios-15-weather-app-shows-off-a-whole-lot-of-dark-sky/ and https://www.phonearena.com/news/apple-weather-app-redesigned-ios-15_id132655
- No use: 9to5Mac's iOS 15 hands-on (its pictures no longer load).

## No reference found

- **Thunderstorm, with or without a bolt**: only text that flashes exist. Nothing here says what shape, colour or brightness Apple's bolt has, or whether it draws one.
- **Fog, mist, haze, dust**: none. Smoke by day is the only murky-air picture.
- **Clear sky at dawn, sunrise, golden hour, sunset and dusk**: none. Only the lower sky under clouds at dusk, sunset and dawn is known.
- **Snow at night, drizzle, moon, smoke at night**: none.
- Partly cloudy at night: not found under that name; the nearest are the 05:22 dawn and the mostly cloudy night.

## Where the app differs most from Apple's

Compared with `/tmp/base/*.png`. Ranked by how much it would change the look.

1. **Clouds reach too far down and break into too many bits.** Ref `partly_cloudy_day__macrumors_ipados16`, `partly_cloudy_sunset__macstories_ios15`; app `like_partly_day`, `fair`, `like_mostly_day`, `like_mostly_eve`. Apple's bases sit at 28-38% of the height; the app's at 60-65%. Direction: fewer, larger masses (3-4 across a landscape screen) hanging from the top edge, a ragged base, clear sky below. With no panels, try a base near 40-45% before going all the way to 35%. Partly cloudy needs real gaps: `like_partly_day` reads as mostly cloudy.
2. **Rain is hairline scratches; Apple's are drops.** Ref `rain_night__idropnews_ios15`, `rain_day_closeup__macrumors_ios16`; app `like_rain_day`, `like_rain_night`, `like_storm_day`. The app's streaks are 1-2 px wide at 1280 with a similar thin shape throughout. Direction: 2-3 times wider, a wedge with a blunt bright lower end and a tail fading to nothing. Shorter on average, about 2-3 times as many faint far drops, plus a few large near ones. Splashes as small round dots.
3. **Daytime clouds are too white and contrasty.** Same iPad ref; app `like_partly_day`, `like_mostly_day`, `fair`. Brightest tenth at 25%: Apple `#bbc7dc`, app `#dce1ee` to `#f3f4fb`, with near-pure white at the top (`#fbfafc`). Direction: lilac-grey body near `#9caec7`, highlights capped around `#c8d2e4` and kept to rims, and sharper cauliflower edges instead of smeared ones.
4. **Overcast by day is too bright, lavender and smeared.** Ref `overcast_day__9to5mac_macos13`; app `like_cloudy_day`, `overcast`. At 25%: Apple `#727c8a` (light `#8d97a4`), app `#a9b1c1` (light `#dbe2f1`). Direction: pull highlights down to `#a0a9b4`-`#afb3bd` (the App Store strip is the lighter limit), shift lavender to neutral slate, show more overlapping lumps with edges. The lower sky is close; Apple is slightly greener (`#58626e` against `#576174`).
5. **Snow by day is too dark and heavy.** Ref `snow_day__macrumorsforum_wwdc21`; app `like_snow_day`, `snow`. Apple `#b8cae9 #9aaac9 #7487a5 #6e84a3 #587297`; app like_snow_day `#8ea4c2 #91a7c3 #5e7592 #4f6684 #4a6080`. Direction: lift the whole sky by roughly 15-30%, most at the top; make cloud a pale periwinkle glow. Flakes softer, more transparent and more varied in size, rather than hard white specks.
6. **Night cloud hue is off, and swapped in rain.** Refs `mostly_cloudy_night__9to5mac_macos13`, `rain_night__idropnews_ios15`; app `like_mostly_night`, `like_rain_night`, `like_storm_night`. Mostly cloudy: Apple's lit cloud is violet `#414461`, the app's grey `#3b4257` (`like_partly_night` already has the right violet). Rain: Apple has purple-grey cloud `#595f71` over teal-navy sky `#243142`; the app has teal cloud `#4b586a` over purplish sky `#282e3d`. Direction: swap those two hues. Heavy rain at night should be nearer neutral charcoal (`#454d5b` over `#2e303d`).
7. **Dusk and sunset under cloud: wrong lower sky.** Refs `partly_cloudy_dusk__macrumorsforum_wwdc21`, `mostly_cloudy_dusk__macrumors_ios15`, `partly_cloudy_sunset__macstories_ios15`; app `like_partly_dusk`, `like_mostly_eve`, `partly_dusk`. Dusk at 50/75/95%: Apple `#54567c #75687c #8a6769` and `#5e5f85 #857581 #9d766b`; app `#6d526c #46416b #655371`. Direction: violet-blue only at half height, then lighten steadily to clay. Near sunset Apple is bluer in the middle (`#7381af`) and copper at the bottom (`#ba856e`; app `#917b87`). Cloud pink should be dustier (`#bd94a0`, app `#c69793`) with crisper edges. The exact sun height may differ between the pictures.
8. **Rain by day is too dark and blue in the lower half.** Ref `rain_day__macstories_ios15`; app `like_rain_day`, `rain`. At 50/75/95%: Apple `#64758a #536476 #3f5065`; app like_rain_day `#4b5e74 #3c4f65 #36475e`, rain `#596e89 #4b627f #475c7a`. Direction: use Apple's values, with a gradual fall rather than a step under the clouds. Add torn bright patches to the cloud, which now looks like smooth pillows.
9. **Smoke has a sun disc and visible cloud banks.** Ref `smoke_day__idropnews_ios15`; app `air_smoke` (and probably `air_haze`, for which there is no reference). Direction: no disc, a wide peach glow `#f9ead8` at the top edge, warm grey `#c4bfbe` to `#b1afb2`, blotch contrast cut by about half. The app's brown bottom (`#655654`) cannot be checked: the reference shows only the top of the screen.
10. **Sun flare details.** Refs `clear_midday__9to5mac_macos13`, `mostly_sunny_morning__appstore_ipad`; app `scene_midday`, `scene_morning`, `golden`. Apple's halo is larger (radius 19-20% of the width against about 16%) and fades out above; its inside is warm grey, while the app's is a mauve disc with an even rim. Ghosts are bigger, filled and clearly visible; the app's are faint rings. The app's long rays are stronger than any seen here. Direction: halo +20%, brightest on the lower arc, no mauve fill, 3 filled ghosts, weaker long rays.

**Already close, leave alone.** Clear day gradient: at 50/75/95% `scene_midday` is `#3673b8 #4989cf #5b98dc`, against `#3378bb #498ccf #589cde` under a high June sun; `scene_morning` matches the low-sun picture. Clear night: `scene_night` `#0b0c1c #131529 #1d2036 #252b45 #2c3959` is within a few steps of Apple, which is slightly bluer and lighter in the lower half (`#232642 #2b3453 #324060`). App stars are a little more uniform in size and spread further down.
