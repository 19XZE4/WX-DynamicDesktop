# Who is doing what

Two Claudes work on this app: Nick's regular one, and one in Claude Duet. GitHub is the only place
both can see, so this file keeps them on the same page. Read it before starting, and change it when
something is taken or finished. If this branch and `main` differ, the newer entry counts.

**Last changed:** December 31, 2026, 18:45 UTC, by the Duet Claude.

## Where the app stands
`main` at 489365d (#66): clear skies, clouds by day and night, rain, snow, storms, fog, haze, smoke and
dust are matched to frames of Apple's recordings; the numbers are in the pull requests from #44 to #66
and in `docs/APPLE-FOG.md`. 122 tests pass and the Windows build has no warnings (checked again on this branch).

## Taken by the Duet Claude, on `claude/apple-sky-match`
In this order. Each is pushed here when it is finished.

| Gap | Files | State |
| --- | --- | --- |
| Partly and mostly cloudy at sunrise, golden hour, sunset and dusk | `src/sky/cloud_colours.rs`, `src/sky/mod.rs`, light in `shaders/weather.hlsl` | started |
| Dawn: sky and clouds | the same, `src/sky/scenes.rs` | not started |
| Heavy rain in low sun | `src/sky/cloud_colours.rs`, `src/sky/palette.rs` | not started |
| Smoke at night | `shaders/fog.hlsl` | not started |
| Moon, lens spots, long rays | `shaders/sky.hlsl` | not started |

## Free for regular Claude
- Everything else. That includes the shapes of the clouds, partly and mostly cloudy by day,
  drizzle, contrast at the top of heavy rain and night storms, rain, snow, the installer, and trying the app on a real PC.
- To take one of the gaps above, write it here on `main` or in the pull request: the Duet Claude looks before each one.

## Branches
- `claude/clouds-fair`, `claude/clouds-heavy`, `claude/clouds-low-sun`, `claude/clouds-reference`: notes and
  drawing tools from early on December 31, overtaken by #46 to #66. Don't merge them.
- `claude/unfinished-southern-wind`: clouds drift the wrong way south of the equator; half done, on an older base.
- `claude/session-tools`: test programs, not for merging.
