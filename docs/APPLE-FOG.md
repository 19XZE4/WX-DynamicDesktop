# Fog, haze, smoke and dust: Apple's measured, and ours fitted to it

Sources, all on YouTube: `K2FORcmweMM` (iPhone, day, nothing on top; smoke 316-325 s, haze 331-342 s, fog
347-359 s, dust 364-388 s), `MA6SOC-2rZs` (iPhone; night: dust 6-10 s, fog 90-96 s, haze 98-103 s; day: fog
49-53 s, haze 84-88 s) and `IVPH75zAhNI` (iPad, haze at night, 27 s). Smoke at night: no recording, so ours
is a guess. The video's frames were drawn to a canvas from page JavaScript and measured there, never taken
from screenshots, which are too red. Heights are fractions of the screen; speeds are screen heights a second.

## How Apple's is built, and ours
1. A gradient, brightest at 35 to 45% of the height by day.
2. Banks that slide left, slower at the top. They end at 65 to 70% of the height in every recording.
3. A thinner sheet at the same heights as the lower banks, about three times as fast.
4. Banks add the same amount to red, green and blue, as pale cloud over a gradient does. By night less
   than by day: ours uses 0.60 for fog, 0.36 for haze, 0.80 for dust, from a second reading of narrow areas.
5. In haze and smoke by day, a sun whose red reaches farther out than its blue: excess over the air
   falls as exp(-(d/s)^2), s in screen heights for red, green, blue: haze .095 .072 .057, smoke .110 .082 .050.

`wx_fog` does the same with three sheets of the fog texture. Colours, how much the banks stand out and
the fast sheet's share are curves with 11 control points each, for every condition.

## Speeds of the sheets
Read from how rows shift over 1 and 2 seconds, once everything broader than a tenth of the height is
taken off. Recordings disagree on haze, so ours lies between them.

| | Top | Banks | Fast sheet | Ours: top, banks, fast |
| --- | --- | --- | --- | --- |
| Fog | 0.014 to 0.016 | 0.019 to 0.024 | 0.059 to 0.064 | 0.018, 0.022, 0.061 |
| Haze, old iPhone | 0.009 | 0.0125 to 0.0145 | 0.050 | 0.014, 0.017, 0.056 |
| Haze, new iPhone | 0.015 to 0.018 | 0.018 to 0.019 | 0.044 to 0.046 | |
| Haze, iPad | 0.022 | 0.019 to 0.021 | 0.063 to 0.070 | |
| Smoke | 0.009 | 0.011 to 0.013 | 0.050 | 0.011, 0.013, 0.052 |
| Dust | 0.020 to 0.026 | 0.022 to 0.026 | 0.094 | 0.021, 0.026, 0.094 |

## Ours against the pass marks
Drawn with Wine, landscape, cut to a phone's width, at three moments (contrast: seven while fitting).
- Colour (6 of 255 at each 5% of the height): by day at most 2.6 fog, 3.7 haze, 5.4 smoke, 3.7 dust; by
  night at most 2.0 for fog, haze and dust. PASS.
- Speed (10%): the banks and the fast sheet pass, haze and smoke as far as the recordings agree. The very
  top of fog is about 20% fast and of smoke and dust within 20%, because all share one ratio.
- Contrast (15%): passes at most heights. Outside it: haze and smoke high up (Apple's is one moment, with
  the sun in it), single heights of the others.
- How much of the picture the fast sheet makes up was lowered for haze and fog after an independent check
  (PASS-FAIL.md): it stood out up to twice as much as in Apple's.
- Feature size (10%): half-widths across are 0.04 to 0.06 of the height at ours and mostly 0.03 to 0.06 at
  Apple's; fog's banks near the middle are twice as broad in the one recording there is. Not settled.

## Average colour (red, green, blue) and spread (standard deviation) by height
| Height | Fog | Haze | Smoke | Dust |
| --- | --- | --- | --- | --- |
| 0.05 | 126 138 154, 3.0 | 216 199 179, sun | 198 190 185, sun | 179 163 144, 4.8 |
| 0.10 | 128 140 155, 2.4 | 214 199 181, sun | 195 187 184, sun | 182 165 147, 6.0 |
| 0.20 | 122 132 147, 4.7 | 201 191 177, 4.6 | 180 178 180, 8.3 | 173 156 139, 3.9 |
| 0.30 | 127 137 150, 5.8 | 202 197 188, 8.2 | 178 176 180, 7.3 | 173 156 140, 6.1 |
| 0.40 | 127 137 150, 8.5 | 199 198 192, 4.1 | 174 171 175, 6.9 | 169 152 136, 7.9 |
| 0.50 | 115 125 139, 9.6 | 188 191 189, 3.4 | 158 155 159, 9.2 | 158 141 125, 5.5 |
| 0.60 | 104 114 128, 6.6 | 171 175 174, 4.3 | 138 134 138, 6.6 | 150 131 115, 4.4 |
| 0.70 | 95 105 118, 1.5 | 153 160 159, 1.7 | 120 112 115, 2.0 | 144 125 108, 1.1 |
| 0.80 | 91 101 115, 0.5 | 142 150 150, 1.6 | 111 100 100, 1.3 | 142 120 102, 0.8 |
| 0.90 | 90 100 113, 0.8 | 130 139 139, 1.2 | 102 88 86, 1.8 | 140 117 99, 0.6 |

## Earlier reading: best single speed over one step (1 s for fog and smoke, 1.5 s for haze and dust)
| Height | Fog | Haze | Smoke | Dust |
| --- | --- | --- | --- | --- |
| 0.1 | 0.016 | 0.001 | 0.002 | 0.022 |
| 0.2 | 0.022 | 0.015 | 0.012 | 0.024 |
| 0.3 | 0.032 | 0.023 | 0.016 | 0.067 |
| 0.4 | 0.035 | 0.023 | 0.020 | 0.019 |
| 0.5 | 0.032 | 0.024 | 0.017 | 0.016 |
| 0.6 | 0.028 | 0.013 | 0.014 | 0.019 |

The sun holds the top of haze and smoke still.

## Left
- Nick's verdict, moving.
- A second recording of fog, smoke and dust by day, to tell what is Apple's from what is one moment.
