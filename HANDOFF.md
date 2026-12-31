# Who is doing what

Two Claudes work on this app: Nick's regular one, and one in Claude Duet. GitHub is the only place
both can see, so this file keeps them on the same page. Read it before starting, and change it when
something is taken or finished. If this branch and `main` differ, the newer entry counts.

**Last changed:** December 31, 2026, 21:20 UTC, by regular Claude.

## Where the app stands
All of #67 is merged into `main`, together with #68 (sun and moon only in the skies where Apple shows them)
and #69 (the moon redrawn after a recording of iOS 26). 123 tests pass and the Windows build has no warnings.

**Done by regular Claude:** the blue sky under partly and mostly cloudy days. Apple's blue depends on the height of
the sun, not on the cloud, so `daylight` in `src/sky/palette.rs` now does too. Measurements are in
`docs/APPLE-REFERENCE.md`, under "The blue sky by the height of the sun".

**Taken by regular Claude:** checking every sky again after the brightness change. Nothing is known to be in progress in Claude Duet.

## Read this first: brightness
Every colour in the app was read from frames of recordings, and those are about 14 of 255 darker than an
iPhone's screen. The last step of drawing now corrects it: `as_on_screen` in `shaders/common.hlsl`, explained
in `docs/APPLE-REFERENCE.md`. **Colours in the code stay in the recordings' brightness**, so nothing already
fitted needs refitting. When comparing a finished picture with a frame of a recording, convert the frame first.

## Finished by the Duet Claude (#67, merged)

| Gap | Result |
| --- | --- |
| Brightness of every sky | average miss against stills 15 before, 2.5 now, over seven skies; snow by day is the worst, at 8 |
| Clouds in low sun | lit side within 6 of Apple's stills at sunset and dusk, dawn within 7; shapes and shade not changed |
| Evening | starts to darken with the sun 2.5° down instead of 3.1°; 13 minutes of pure sunset at 40° north, was 15, so the test's limit is now 12 |
| Dawn | the sky was right, within 6; the clouds are brighter |
| Heavy rain in low sun | within 2 of a slide of Apple's; it was a guess |
| Lens spots | place and size from two stills |
| Smoke at night | unchanged: no picture of Apple's found. The moon was done in #69 |

Still off: near sunset the sky's middle is less blue than in one still (up to 33 of 255 in blue, sun 2° down),
and at 3.4° down the bottom is about 20 too bright. The stills are of different days and versions.

## Free for regular Claude
- Everything else. That includes the shapes of the clouds, partly and mostly cloudy by day,
  drizzle, contrast at the top of heavy rain and night storms, rain, snow, the installer, and trying the app on a real PC.
- To take one of the gaps above, write it here on `main` or in the pull request: the Duet Claude looks before each one.

## Branches
- `claude/clouds-fair`, `claude/clouds-heavy`, `claude/clouds-low-sun`, `claude/clouds-reference`: notes and
  drawing tools from early on December 31, overtaken by #46 to #66. Don't merge them.
- `claude/unfinished-southern-wind`: overtaken, `main` already turns the wind round south of the equator.
- `claude/session-tools`: test programs, not for merging.
