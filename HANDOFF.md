# Handoff: branch `claude/polish-and-fixes`

For whoever carries on, regular Claude included. This branch was made in a separate session on
December 31, 2026, while Nick's usual one was out of usage. It never touched `main`, pull request
#22 or #22's branch.

- **Base:** the head of #22 (87613ed, "Bring the clouds closer to Apple's"), so it contains #22.
- **Status:** see "Done", "In progress" and "Next" below. Each push builds and passes `cargo test`.

## Done
- About 35 bugs fixed: see the commits between 87613ed and this one, grouped by merge commit
  (live, math, shaders, desktop, everyday, installer, preview, perf, pace, sweep).

## In progress
- Cost and smoothness patches. Then the clouds, which Nick wants "functionally identical in
  appearance" to Apple's. Four branches work on them from this one: `claude/clouds-reference*`,
  `claude/clouds-fair*`, `claude/clouds-heavy*`, `claude/clouds-low-sun*`. They are merged here.

## Apple's look
`docs/APPLE-REFERENCE.md`: colours measured from published pictures, their sources, and a ranked
list of where the app differs.

## Build and test
See "Building and looking at it on Linux" in PARTS.md. No GitHub Actions: Nick does not want to pay for them.
