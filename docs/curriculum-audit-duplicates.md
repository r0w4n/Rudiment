# Catalogue duplicate audit evidence

This note records the mechanical duplicate check from the #858 musical audit
and the focused regression slice (issue #869). It makes no musical judgement
about whether a sticking pattern is correct for its source standard.

## What was checked

`web/tests/catalogue_identity.rs` parses every manifest entry's tracked MIDI and
builds a sorted canonical event list from:

- rational quarter position (ticks divided by PPQ, so encoding resolution does
  not matter),
- note and channel,
- velocity,
- note duration, and
- parsed sticking (`R`/`L` from MIDI lyric meta events; `F` or missing is
  reported as unknown by the parser).

Two comparisons are kept separate:

1. **Note-event identity** (the #858 comparison) excludes sticking. It matches
   for five catalogue groups:
   - `f02_singles_eighths` / `f05_doubles_eighths`
   - `f04_singles_sixteenths` / `f06_doubles_sixteenths`
   - `pas01_single_stroke_roll` / `pas06_double_stroke_open_roll`
   - `pas17_double_paradiddle` / `pas19_single_paradiddle_diddle`
   - `pas24_flam_paradiddle` / `pas25_single_flammed_mill`
2. **Full-event identity** includes parsed sticking. Each of the five groups
   differs by sticking lyrics (for example F02 alternates `R`/`L` while F05
   uses `R R L L` groups; PAS17 and PAS19 carry different sticking sequences).

One full-event identity group remains by design: `f02_singles_eighths` and
`pas04_multiple_bounce_roll`. Issue #813 documented this equivalence and made
PAS04's buzz lesson unscored and optional; its manifest entry keeps
`technique_lesson: true` and an `unscored_drill`, and the scored mode is named
as a hand-pulse timing study. The test rejects any other full duplicate and
re-checks that rationale so the equivalence cannot become silent.

## Evidence limit

MIDI lyric values establish what the authored file encodes as sticking. They do
not prove that the sticking is the correct PAS source-standard execution, that
a learner sees it unambiguously, or that it is physically playable. Those
questions remain with the human/source-standard review tracked by #867 and #868.
The parser reports both `F` and a missing lyric as unknown; explicit right/left
foot resolution requires a structured authoring profile.
