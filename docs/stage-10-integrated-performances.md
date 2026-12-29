# Stage 10 integrated performances (Z05d, #728)

Stage 10 publishes the final Zero to Hero endpoint: three original 16-bar
fixed-study performances. The published prefix is 10 and the route has 128
steps: 119 primary IDs plus nine explicit revisits. Stage 10 has three primary
IDs in family `integrated-performance` (one first teaching and two
consolidation/application), one shared outcome
`integrated-ensemble-performance`, and meets its minimum budget (first
teaching 1, consolidation/application 2, primary IDs 3, families 1).

The endpoint is an advanced fixed-study performance. It does **not** claim
improvisation, musical interaction, professional proficiency, or recorded
ensemble/accompaniment performance. Those limits are in the stage outcome
statement, stage evidence, residual special case and the end-of-route
recommendation text.

## Performance summary

All three performances are 4-bar contrasting sections over 16 bars at 60 BPM,
with at least four literal sections, explicit reading rests, dynamic contrast,
independent lines, an in-file landing or recovery, and a return section that
changes an earlier section instead of repeating a bar:

| ID                                  | Parent (prepared earlier)                        | Primary demand      | Form and observable contrast                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| ----------------------------------- | ------------------------------------------------ | ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `p10_straight_dynamic_fill_landing` | `g07_fill_crash_recovery` (stage 7)              | dynamics            | 4/4 eighth grid, 191 hits, 4 bars × 4. Bars 1–4 medium straight hat groove (hat 80, snare backbeat 80, kick 90 on 1 and 3); bars 5–8 quiet contrast (hat 60, snare 60, kick 75); bars 9–12 loud groove (hat 95, snare 95, kick 100) with bar 12 tom fill (high/mid/floor/snare on eighths 4–7 at 100) replacing the hat; bar 13 crash 100 + kick landing on beat 1; bars 13–16 return to the opening backbeat material on ride cymbal at changed dynamics (ride 85, snare 85, kick 95).                                                                                                                                                                                                                                                                                       |
| `p10_compound_phrase_reading`       | `c03_six_eight_kit_backing` (stage 8)            | reading-variation   | 6/8 eighth grid, 186 hits, 4 bars × 4. Time is closed hat then ride on all six eighths; kick is on dotted pulses 0 and 3 every bar. Bars 1–4 pulse-grouped LH snare reading `[0,1,3]`, `[0,2,4,5]`, `[0,1,3,4]`, `[0..5]` (hat 80, kick 90, snare 80); bars 5–8 quiet sparse pair `[2,5]` every bar (hat 60, kick 75, snare 60, same pair as the stage 8 backing); bars 9–12 loud displaced reading `[0,2,3]`, `[0,1,3,5]`, `[0,2,4]`, `[0..5]` (hat 95, kick 100, snare 95); bars 13–16 return to the opening bars 1–4 reading phrase on **ride** (85) with stronger snare 88 and kick 95.                                                                                                                                                                                   |
| `p10_swing_comping_recovery`        | `s09_complementary_snare_kick_comping` (stage 9) | musical-application | 4/4 triplet grid, 170 hits, 4 bars × 4. Ride and LF pedal on beats 2 and 4 run through all 16 bars. Bars 1–4 standard ride `[0,3,5,6,9,11]` at 80/80 with displaced LH snare `[2,5,8]`, `[1,7,11]`, `[2,6,8]`, `[0,5,10]` at 90; bars 5–8 changed ride `[0,2,3,6,8,9]` at 60/60 with RF kick taking the four displaced patterns at 80 and no snare; bars 9–12 loud standard ride 95/95 with complementary snare/kick comping from the parent (`snare [2,8]/[1,11]/[2,8]/[0,10]`, `kick [5]/[7]/[6]/[5]`, both 95); bars 13–14 time-only recovery (ride and pedal only); bar 15 crash landing at beat 1 replacing the ride slot (ride positions still `[0,3,5,6,9,11]`) with returning snare `[2,5,8]` at 95; bar 16 standard ride with changed return snare `[1,7,11]` at 95. |

Exact event evidence is checked in `web/tests/exercise_performances.rs` from
literal event tables, not from profiles: every tick, velocity, limb, line,
declared reading silence, section boundary, voice continuity, dynamic contrast,
landing/recovery, independent line, a missed reading event near the end, and
failing mutations (dropped bar 12 fill, removed bar 15 crash landing, altered
bar 9 hat dynamic).

## Bar-level comparison with nearest earlier tasks

| Performance                         | Nearest earlier task and width                           | What stays the same                                                                 | What changes at bar level                                                                                                                                                                          |
| ----------------------------------- | -------------------------------------------------------- | ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `p10_straight_dynamic_fill_landing` | `g07_fill_crash_recovery`, 4 bars (stage 7)              | 4/4 60 BPM, crash recovery after a fill, backbeat/kick groove roles                 | Expanded to four 4-bar sections: bars 1–4 medium, 5–8 quiet, 9–12 loud with a new bar 12 tom fill, bar 13 crash+kick landing and bars 13–16 ride-cymbal return at 85/85/95; parent is 4 bars only. |
| `p10_compound_phrase_reading`       | `c03_six_eight_kit_backing`, 4 bars (stage 8)            | 6/8 60 BPM, kick on dotted pulses, parent snare pair `[2,5]` retained in bars 5–8   | Expanded to four 4-bar reading sections; sparse pair becomes section B, displaced reading added in bars 9–12, and bars 13–16 return to bars 1–4 phrase on ride with louder dynamics.               |
| `p10_swing_comping_recovery`        | `s09_complementary_snare_kick_comping`, 4 bars (stage 9) | Triplet swing ride/pedal time, complementary snare/kick patterns, off-pedal comping | Parent's exact snare/kick patterns appear as the loud bars 9–12; new displaced bars 1–4, kick-only quiet bars 5–8, time-only recovery bars 13–14, crash landing bar 15 and changed return bar 16.  |

## Publication, residual gaps and checks

- All earlier components are prepared by earlier tasks: fill/crash recovery
  (stage 7), 6/8 kit backing (stage 8), and four-limb complementary comping
  (stage 9). Each performance is a distinct parent edit with explicit
  invariants.
- Stage 10 outcome statement and complete-route text state the fixed-study
  scope and the limits on improvisation, musical interaction and professional
  proficiency. The end-of-route recommendation says all published stages 0–10
  complete with the honest endpoint scope and suggests maintenance revisits.
- Residual gaps after regeneration: **no stage-budget gaps remain** in the
  Z01 gap register (stages 0–10 all meet their recorded minimum budgets).
  Residual limits stay documented under special case `advanced-ensemble-gap`:
  no improvisation claim, no musical-interaction claim, no professional
  proficiency claim, no ensemble/accompaniment audio, and no held-out
  assessment probes in teaching.
- No held-out assessment probe was added. New IDs are primary stage 10 only;
  the route has no unseen form, warm-up or held-out probe. Skill tags cover all
  seven areas with every weight below 20, so the five focused-path golden
  fingerprints and order are unchanged.
- Equipment requirements are full kit where the form uses kit voices; the
  documented practice-pad fallback reports missing kit and never awards kit
  evidence. Direct launch with incomplete gear shows the override, records no
  attempt, and fabricates no evidence.

```sh
cargo test -p rudiment-web --locked --test exercise_performances
cargo test -p rudiment-web --locked --test stage_map
cargo test -p rudiment-web --locked --test exercise_comping
cargo test -p rudiment-web --locked --test difficulty_calibration
cargo test -p rudiment-web --locked --bin rudiment-web
```

Expected: `exercise_performances` 1 passed; `stage_map` 4 passed;
`exercise_comping` 1 passed; `difficulty_calibration` 4 passed; binary tests
291 passed, 1 ignored (including the stage 10 complete/interrupted history,
bypass, incomplete gear, focused-path golden and honest end-state test).
