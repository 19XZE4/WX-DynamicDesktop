# Handoff: branch `claude/polish-and-fixes`

For whoever carries on, regular Claude included. This branch was made in a separate session on
December 31, 2026, while Nick's usual one was out of usage. It never touched `main`, pull request
#22 or #22's branch.

- **Base:** the head of #22 (87613ed, "Bring the clouds closer to Apple's"), so it contains #22.
- **Status:** stopped at Nick's request on December 31, 2026. The Windows build has no warnings and all
  76 tests pass. Seen only under Wine: never run on a real PC. The version for Nick's PC has not been built.
- **Not reviewed as a whole:** the merged bug fixes were each checked by their author. A fresh review
  of the lot had only started.

## Start here
1. Carry on with #22 as before: nothing here changes it. This branch already contains it, so if #22 gets new
   commits, merge them into this branch; if #22 is merged to `main`, merge `main`.
2. Decide on this branch: review it, try it on Nick's PC, then merge it. It touches most files.
3. Then the clouds (see "Next").

## Branches
| Branch | State |
| --- | --- |
| `claude/polish-and-fixes` | this one: finished, builds, tested |
| `claude/clouds-heavy` | overcast, rain, snow, storm: notes in `docs/HEAVY-SKIES.md`, look not changed yet |
| `claude/clouds-low-sun` | dawn to dusk: notes in `docs/CLOUDS-LOW-SUN.md`, look not changed yet |
| `claude/clouds-fair` | scattered to mostly cloudy: notes in `CLOUDS-FAIR.md`, look not changed yet |
| `claude/clouds-reference` | Apple measurements and a comparison tool: was not on GitHub when this was written |
| `claude/unfinished-southern-wind` | clouds drift the right way south of the equator: app builds, one test call in `state.rs` still needs the new argument |
| `claude/session-tools` | test programs and sweep pictures, not for merging |

## Done
- About 35 bugs fixed: see the commits between 87613ed and this one, grouped by merge commit
  (live, math, shaders, desktop, everyday, installer, preview, perf, pace, sweep).
- Graphics work roughly halved for clouds and cut to a tenth for fog, counted from the compiled
  shaders at 1440p, not measured on a real card. Pictures differ by at most 6 of 255 levels.
- Frame rates: sunrise, golden hour and sunset 1 a second instead of 12, fog 15 instead of 30, closed
  calm sky 10 instead of 15, broken clouds in strong wind 30 instead of 15.
- Cloud layers fade in from nothing instead of popping up. The sun no longer shoots up at sunrise.
- `--render @list.txt` draws many frames from one start; `ci/sweep.py` finds jumps.

## Next, in order
1. The clouds. Nick wants them "functionally identical in appearance" to Apple's. No cloud look has been changed
   since #22. The biggest differences, from `docs/APPLE-REFERENCE.md`: Apple's clouds end at 28 to 38% of the
   height and the app's at 60 to 65%, in fewer, larger masses; the app's day clouds are too white; rain is
   hairlines instead of wedge-shaped drops; overcast is too bright, snow too dark; in rain at night the hues
   of cloud and sky are swapped. No reference was found for storms, fog, or how fast anything moves.
   Every cloud layer must fade in from zero as its amount grows.
2. The sun's flare and the night sky against the same reference (not started).
3. A fresh review of this branch, and an endurance run.
4. Performance on a real PC with `--measure`, then a new installer.

## Known and left alone
- Clouds drift the wrong way south of the equator: half done, see "Branches".
- The weather is still fetched every 30 minutes while the PC is locked. Harmless.
- Over Remote Desktop the sky runs at its full frame rate.
- The preview has no time slider on purpose: Nick's scene list replaced it in #5.

## Apple's look
`docs/APPLE-REFERENCE.md`: colours measured from published pictures, their sources, and a ranked
list of where the app differs.

## Build and test
See "Building and looking at it on Linux" in PARTS.md. No GitHub Actions: Nick does not want to pay for them.
