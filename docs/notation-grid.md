# Notation grid representation (issue #812)

The engraved score preserves the authored offbeat timing. Metronome, playback
and scoring all use `ExpectedHit::beat`; the renderer uses
`ExpectedHit::notation_beat`. Grid inference now selects both a rhythmic grid
and a starting phase, and quantises onsets to that phased grid.

For PAS20 Flam and PAS31 Drag this keeps the three principals in every bar on
the ands of 1, 2 and 3 (`beat` 0.5, 1.5 and 2.5 in each 4/4 bar). The opening
rest is engraved before the and-of-1 principal, and every grace attaches to
the principal it ornaments and shares that principal's notation beat. The
grace-to-principal interval remains the authored offbeat interval for scoring
and playback. On-beat exercises infer phase zero and keep their existing
engraving.

Regression coverage lives in `web/tests/flam_drag_notation.rs` (parser,
grace attachment, and 60 BPM replay from displayed onsets plus raw authored
onsets) and `tests/e2e/flam-drag-notation.spec.ts` (rendered notehead and
playhead alignment against displayed notation beats).
