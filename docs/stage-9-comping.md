# Stage 9 independent comping (Z05c, #727)

Stage 9 is published after the separately prepared stage 8 RH ride phrase and
LF pedal on beats 2 and 4. The published prefix is 9 and the Zero to Hero route
had 125 steps at Z05c (116 primary IDs and nine explicit revisits, including
two stage 9 returns to reading and control tasks); Z05d later grows the route
to 128 steps with three stage 10 primary IDs.

| ID                                     | Role                      | Primary demand    | Changing reader and fixed voices                                                                   |
| -------------------------------------- | ------------------------- | ----------------- | -------------------------------------------------------------------------------------------------- |
| `s09_snare_displaced_responses`        | first teaching            | displacement      | Changing LH snare displaced responses; fixed RH ride phrase and LF pedal on beats 2 and 4.         |
| `s09_snare_long_silence_consolidation` | consolidation/application | silence           | Changing LH snare sparse responses and long rests (full silent bar 3); fixed RH ride and LF pedal. |
| `s09_kick_response_transfer`           | consolidation/application | orchestration     | Changing RF kick takes the known displaced response; fixed RH ride and LF pedal.                   |
| `s09_complementary_snare_kick_comping` | consolidation/application | limb-relationship | Changing LH snare and RF kick complementary phrases; fixed RH ride and LF pedal; four limbs.       |

## Exact musical evidence

All four studies are 4 bars of 4/4 at 60 BPM on a 3-subdivision triplet grid
(grid 3), ending at 7680 ticks. The fixed time in every bar is the stage 8 RH
ride GM 51 at 80 on `[0,3,5,6,9,11]` for bars 1-2 and `[0,2,3,6,8,9]` for bars
3-4 (24 ride attacks), plus LF pedal hi-hat GM 44 at 80 on triplet positions
`q = 3` and `q = 9` (quarter beats 2 and 4) in every bar (8 pedal attacks).
The fixed ride and pedal event list is identical to `s08_swing_pedal_backbeat`.

Triplet positions are `q = 0..11` (`q = 3 * beat + t`). Each study adds:

- `s09_snare_displaced_responses`: LH snare GM 38 at 90 on bars 1 `[2,5,8]`,
  2 `[1,7,11]`, 3 `[2,6,8]`, 4 `[0,5,10]` (12 snare attacks, 36 reading
  rests). No snare on quarter backbeat positions `q = 3` or `q = 9`.
- `s09_snare_long_silence_consolidation`: LH snare GM 38 at 90 on bars 1 `[2]`,
  2 `[8]`, 3 `[]`, 4 `[0,6]` (4 snare attacks, 44 reading rests). Bar 3 is a
  full silent snare bar while the ride and pedal time continue; bar 4 returns
  on beat 1 with `q = 0`.
- `s09_kick_response_transfer`: RF kick GM 36 at 90 on the same 12 positions
  as the displaced snare study (bars 1 `[2,5,8]`, 2 `[1,7,11]`, 3 `[2,6,8]`,
  4 `[0,5,10]`), with 36 RF reading rests and no snare. Every kick position is
  distinct from the LF pedal positions `q = 3` and `q = 9`.
- `s09_complementary_snare_kick_comping`: LH snare GM 38 at 90 on bars 1
  `[2,8]`, 2 `[1,11]`, 3 `[2,8]`, 4 `[0,10]` (8 attacks, 40 reading rests);
  RF kick GM 36 at 90 on bars 1 `[5]`, 2 `[7]`, 3 `[6]`, 4 `[5]` (4 attacks).
  Snare and kick never share a triplet position, both stay off the backbeat
  quarters and pedal positions, and every tick uses distinct limbs (RH, LH, RF,
  LF) at most four simultaneous.

## Returns, publication and boundaries

- Outcome `comping-chart`: `s09_snare_displaced_responses` first teaching;
  `s09_snare_long_silence_consolidation` and `s09_kick_response_transfer`
  consolidation/application. Outcome `coordination-song-form`:
  `s09_complementary_snare_kick_comping` consolidation/application as the
  integrated four-limb application.
- Family `comping-over-time`. Stage 9 `minimum_budget`: first teaching 1,
  consolidation/application 3, primary IDs 4, families 1. Both named outcomes
  must be met for stage 9 completion.
- Revisits: `stage-9-l04-reading-foot-return` returns to
  `l04_reading_foot_transfer` (reading task) and
  `stage-9-l04-pedal-control-return` returns to `l04_pedal_foot_independence`
  (control task), both with explicit changed demands and no duplicate primary
  credit.
- Equipment: ride cymbal and hi-hat/hi-hat pedal in every study; snare added
  for snare studies; bass drum/bass-drum pedal added for kick studies. The
  practice-pad alternative is available in the stage map with a note stating
  the missing kit evidence and never awards kit evidence.
- Skill tags: groove 18, limb-independence 18, reading 15, foot-technique 14,
  fills 12; no syncopation tag and all weights below the focused thresholds
  (20), so focused-path fingerprints stay unchanged.
- Stage 10 was published later by Z05d (#728). No assessment probe was
  added.

## Focused check

```sh
cargo test -p rudiment-web --locked --test exercise_comping
cargo test -p rudiment-web --locked --test stage_map
cargo test -p rudiment-web --locked --bin rudiment-web
```

Expected: `exercise_comping` 1 passed (including missing/doubled backing-line
mutations, wrong-voice scoring fixture, fixed-time and limb-feasibility checks);
`stage_map` 4 passed; binary tests 290 passed, 1 ignored at Z05c (291 passed,
1 ignored after Z05d), including the stage 9 equipment alternative,
missing-outcome reason, bypass and shared-history test.
