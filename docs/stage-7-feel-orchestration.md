# Stage 7 — contrasting feels and orchestration (#724, Z04e)

Stage 7 is published after stage 6 (prefix 7). The existing G05 straight
sixteenth-funk and triplet-shuffle contrasts remain first teaching and
consolidation, and four G07 studies add hat articulation, ride transfer and
crash recovery over the known F15 eighth-note backing. No new engine or clock
is added.

## Studies and golden interleaved order

Stage 7 order: `g05_sixteenth_funk_groove`, `g07_closed_to_open_hat`,
`g07_ride_pulse_transfer` (first teaching), then `g07_displaced_hat_opening`,
`g07_fill_crash_recovery`, `g05_shuffle_groove_jazz` (consolidation). The
existing `stage-7-l03-nested-cycles` revisit is now published in this stage;
`g05_shuffle_groove_jazz` also keeps its stage-8 swing revisit.

| ID                          | Parent                     | Focus                                                                                                                                                        |
| --------------------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `g07_closed_to_open_hat`    | `f15_basic_groove_eighths` | Bar 3 opens the hat on beat 4 (GM 46), closes with the pedal on 4& (GM 44), and bar 4 starts with an explicit closed hat (GM 42).                            |
| `g07_ride_pulse_transfer`   | `f15_basic_groove_eighths` | All 32 F15 eighth-hat positions move to ride (GM 51) on the same ticks; kick 1/3 and snare 2/4 are unchanged.                                                |
| `g07_displaced_hat_opening` | `g07_closed_to_open_hat`   | Bars 2 and 4 open the hat earlier on 3& (GM 46), close with the pedal on beat 4 (GM 44), and restore closed hat on 4& (GM 42).                               |
| `g07_fill_crash_recovery`   | `g06_tom_fill_transfer`    | Bar 3 carries a four-stroke descending tom fill after a half groove; bar 4 beat 1 is only crash (RH) plus kick (RF), then a complete F15 groove bar follows. |

All four studies use explicit limb assignments (RF kick, LH snare, RH hat/ride/
crash, alternating RH/LH toms: high tom RH, mid tom LH, mid tom RH, floor tom
LH; LF pedal closure), exact dynamics (kick 90, taps 80, crash accent 100), and
explicit closed-hat (GM 42) voice-specific system rests on D's fill beats.
Equipment
metadata requires hi-hat plus hi-hat pedal for A/B, ride cymbal for C and crash
cymbal for D; the practice-pad fallback states that a pad cannot evidence the
pedal closure, ride voice or crash landing, so unsupported gear never claims
full evidence.

## Evidence and focused checks

`web/tests/exercise_feel_orchestration.rs` reconstructs every event from the
musical brief, checks profile reconciliation, GM 46→44 sequencing and feasible
closed/open states, ride pulse preservation, the crash+kick landing without a
third hand, the complete following groove bar, exact dynamics and equipment
guidance, lower canonical scores when a required voice is dropped, failing
mutations (wrong closure voice, hand limb on pedal, third hand at landing,
missing open hat), and the golden stage-map order.

```sh
cargo test -p rudiment-web --locked --test exercise_feel_orchestration
cargo test -p rudiment-web --locked --bin rudiment-web stage_programme
cargo test -p rudiment-web --locked --test stage_map
```

Expected in this checkout: `exercise_feel_orchestration` 1 passed;
`stage_programme` 15 passed; `stage_map` 4 passed. Regenerate the matrix with
`UPDATE_STAGE_MAP=1 cargo test -p rudiment-web --locked --test stage_map`.
