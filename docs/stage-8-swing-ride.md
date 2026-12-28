# Stage 8 swing ride timekeeping (Z05b, #726)

Stage 8 is published with both named outcomes: `compound-meter` (Z05a 6/8
studies) and `swing-repertoire` (these four original 4/4 swing ride studies).
The published prefix is 8 and the Zero to Hero route has 119 steps (112
primary IDs and seven explicit revisits).

| ID                                | Role                      | Primary demand      | Swing ride work                                                                         |
| --------------------------------- | ------------------------- | ------------------- | --------------------------------------------------------------------------------------- |
| `s08_swing_ride_skip_notes`       | first teaching            | subdivision         | 6, 5, 5 and 4 ride attacks per bar; selective skip notes omitted from long-short pairs. |
| `s08_swing_changed_phrase`        | consolidation/application | displacement        | Standard skips on 2a/4a in bars 1-2; displaced skips on 1a/3a in bars 3-4.              |
| `s08_swing_pedal_backbeat`        | consolidation/application | limb-relationship   | Same ride phrase plus LF pedal hi-hat on quarter beats 2 and 4.                         |
| `s08_swing_sparse_snare_transfer` | consolidation/application | reading-limb-demand | Sparse LH snare (two attacks per bar) with 40 reading rests over continuing time.       |

## Why this is not G05

G05 (`g05_shuffle_groove_jazz`) is the shuffle precursor, with an unbroken
long-short triplet pair on closed hat in every bar. The stage 8 family keeps
quarter ride pulses on the ride cymbal and changes the swing rhythm per bar:
it omits selected skip notes, then displaces them in a changed phrase, then
adds independent pedal and a sparse snare reading line. The G05 revisit
`stage-8-g05-swing-transfer` returns with an explicit contrast objective and
changed demand; it does not replace either stage 8 outcome.

## Exact musical evidence

All four studies are 4 bars of 4/4 at 60 BPM on a 3-subdivision triplet grid
(grid 3), ending at 7680 ticks. Triplet positions are `q = 0..11`, where
`q = 3 * beat + t` and `t = 2` is the swung 2/3-beat skip note.

- `s08_swing_ride_skip_notes`: RH ride GM 51 at 80. Bar 1 `[0,3,5,6,9,11]`,
  bar 2 `[0,3,6,9,11]`, bar 3 `[0,3,5,6,9]`, bar 4 `[0,3,6,9]` (20 attacks).
- `s08_swing_changed_phrase`: RH ride GM 51 at 80. Standard `[0,3,5,6,9,11]`
  in bars 1-2; changed `[0,2,3,6,8,9]` in bars 3-4 (24 attacks).
- `s08_swing_pedal_backbeat`: same 24 RH ride attacks; LF pedal hi-hat GM 44 at
  80 on `q = 3` and `q = 9` (quarter beats 2 and 4) in every bar (8 pedal
  attacks, 32 total). Ride attacks and velocities are identical to the parent.
- `s08_swing_sparse_snare_transfer`: same ride and pedal time; LH snare GM 38
  at bars 1 `[1,6]`, 2 `[4,8]`, 3 `[0,5]`, 4 `[2,7]`, velocity 95 on `q = 0`
  and `q = 6` otherwise 90 (8 snare attacks, 40 total). The other 40 triplet
  positions are declared LH reading silences. No snare falls on backbeat
  quarters `q = 3` or `q = 9`; ride and pedal continue there.

## Parent chain and mapping

- Parents: G05 -> `s08_swing_ride_skip_notes` ->
  `s08_swing_changed_phrase` -> `s08_swing_pedal_backbeat` ->
  `s08_swing_sparse_snare_transfer`. Each edge has one primary demand,
  recorded above, and a structured parent edit with explicit invariants.
- Outcome `swing-repertoire`: `s08_swing_ride_skip_notes` first teaching;
  the other three consolidation/application; family `swing-ride-time`.
  Stage 8 also keeps the three `c0*` `compound-meter` studies.
- Stage 8 `minimum_budget`: first teaching 2, consolidation/application 5,
  primary IDs 7, families 2. Both outcomes must be met for stage 8 completion;
  completing only one outcome does not advance routine navigation. Direct
  launch override remains available with no fabricated attempt.
- Equipment required: ride cymbal; hi-hat and hi-hat pedal added for pedal
  studies; snare added for the transfer. Practice-pad fallback notes state the
  missing ride, pedal, snare or kit evidence.
- Skill tags: groove 18, reading 15, foot-technique 12, limb-independence 10;
  no syncopation tag and all weights below the focused Groove/Limb threshold
  (20), so no focused-path golden fingerprint changes.
- No human feel metric is scored. Canonical scoring sees exact triplet-grid
  observations only; the test checks exact positions, gaps, velocities and
  rests, not a swing-ratio judgement.

## Focused check

```sh
cargo test -p rudiment-web --locked --test exercise_swing_ride
cargo test -p rudiment-web --locked --test stage_map
cargo test -p rudiment-web --locked --bin rudiment-web
```

Expected: `exercise_swing_ride` 1 passed (including failing mutations for an
unbroken G05 replacement and a doubled 2/4 backbeat); `stage_map` 4 passed;
binary tests 289 passed, 1 ignored (including the stage 8 both-outcomes gate and
override test).
