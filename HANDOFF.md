# Handoff: branch `claude/polish-and-fixes`

For whoever carries on, regular Claude included. This branch was made in a separate session on
December 31, 2026, while Nick's usual one was out of usage. It never touched `main`, pull request
#22 or #22's branch.

- **Base:** the head of #22 (87613ed, "Bring the clouds closer to Apple's"), so it contains #22.
- **Status:** see "Done", "In progress" and "Next" below. Each push builds and passes `cargo test`.

## Done
- About 35 bugs fixed: see the commits between 87613ed and this one, grouped by merge commit
  (live, math, shaders, desktop, everyday, installer, preview, perf, pace, sweep).
- Graphics work roughly halved for clouds and cut to a tenth for fog, counted from the compiled
  shaders at 1440p, not measured on a real card. Pictures differ by at most 6 of 255 levels.
- Frame rates: sunrise, golden hour and sunset 1 a second instead of 12, fog 15 instead of 30, closed
  calm sky 10 instead of 15, broken clouds in strong wind 30 instead of 15.
- Cloud layers fade in from nothing instead of popping up. The sun no longer shoots up at sunrise.
- `--render @list.txt` draws many frames from one start; `ci/sweep.py` finds jumps.

## In progress
- The clouds, which Nick wants "functionally identical in appearance" to Apple's. Four branches
  work on them from this one: `claude/clouds-reference*`, `claude/clouds-fair*`,
  `claude/clouds-heavy*`, `claude/clouds-low-sun*`. They get merged here one at a time.
- A second look at everything above by fresh reviewers; the sun's flare and the night sky.

## Known and left alone
- Clouds drift the wrong way south of the equator (`state::screen_wind` assumes the view faces south).
- The weather is still fetched every 30 minutes while the PC is locked. Harmless.
- Over Remote Desktop the sky runs at its full frame rate.
- The preview has no time slider on purpose: Nick's scene list replaced it in #5.

## Apple's look
`docs/APPLE-REFERENCE.md`: colours measured from published pictures, their sources, and a ranked
list of where the app differs.

## Build and test
See "Building and looking at it on Linux" in PARTS.md. No GitHub Actions: Nick does not want to pay for them.
