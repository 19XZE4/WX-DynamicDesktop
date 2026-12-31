# Fog, haze, smoke and dust: Apple's measured, for the exact match

Paused on 2026-12-31 at Nick's request, until their usage resets. The app's version is a close
match in colour, made before these finer measurements.

Sources, both on YouTube: `K2FORcmweMM` (day, nothing on top; smoke 316-325 s, haze 331-342 s, fog
347-359 s, dust 364-388 s) and `MA6SOC-2rZs` (night: dust 6-10 s, fog 90-96 s, haze 97-103 s).
Smoke at night: no recording. The video's frames can be drawn to a canvas from page JavaScript and
measured there. Heights are fractions of the phone's screen; speeds are screen heights a second.

## What the measurements say that the app does not do yet
1. **Two or more sheets at each height, at very different speeds.** Plots of one row over time show slow
   broad shapes and, crossing them, thin fast streaks. By eye from those plots: fog slow 0.015, fast
   about 0.07; dust slow 0.025, fast about 0.08; haze slow 0.012, fast about 0.045. The app has one slow
   and one medium sheet. Smoke was recorded but not read.
2. **Tufts add nearly the same amount to red, green and blue** (dust: 0.96 / 0.95 / 1.08), as pale
   cloud laid over the gradient would. The app multiplies the gradient instead.
3. The tufts of fog are finer near the top (half-width 0.04 to 0.06) than near the middle (0.08 to 0.13).
4. The sun's glare in haze and smoke still has to be measured the same way.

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

## Best single speed over one step (1 s for fog and smoke, 1.5 s for haze and dust)
| Height | Fog | Haze | Smoke | Dust |
| --- | --- | --- | --- | --- |
| 0.1 | 0.016 | 0.001 | 0.002 | 0.022 |
| 0.2 | 0.022 | 0.015 | 0.012 | 0.024 |
| 0.3 | 0.032 | 0.023 | 0.016 | 0.067 |
| 0.4 | 0.035 | 0.023 | 0.020 | 0.019 |
| 0.5 | 0.032 | 0.024 | 0.017 | 0.016 |
| 0.6 | 0.028 | 0.013 | 0.014 | 0.019 |

The sun holds the top of haze and smoke still.

## Next
Replace the two sheets in `wx_fog` with a slow broad one and a fast thin one, laid over the gradient as
pale cloud, then fit colours, spread, sizes and speeds to the tables, on a vertical picture first. The
thread "Compare every scene with Apple's" set the pass marks: colour within 6 of 255 at each 5% of the
height, spread within 15%, sizes and speeds within 10%.
