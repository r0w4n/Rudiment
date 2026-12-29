# Stage 6 — independent systems (#723, Z04d)

Stage 6 is published after stage 5 (prefix 6). Its existing first-teaching and
consolidation material (W06/W07/W08 pyramid routines and L03 three-limb
systems) is retained, and four linked L04 studies add a graded sequence of
independent foot decisions. No new engine or clock is added.

## Linked studies

| ID                               | Role / outcome                                     | Parent                        | Change                                                                                                                                                                                           |
| -------------------------------- | -------------------------------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `l04_reading_foot_transfer`      | first teaching / `system-three-limb-nested-cycles` | `l03_three_limb_system`       | Moves the known L03 14-onset reading line to RF kick; hands hold a stable RH closed-hat quarter pulse and LH snare backbeat.                                                                     |
| `l04_pedal_foot_independence`    | first teaching / `system-coordination-pyramid`     | `l04_reading_foot_transfer`   | Adds LF pedal hi-hat (GM 44, pedal articulation): pedal-only offbeats on 1& and 3& in odd bars, simultaneous LF+RF foot attacks on beats 2 and 4 in even bars. Two-bar RF reading cycle.         |
| `l04_changed_cycle_reading`      | consolidation / `system-three-limb-nested-cycles`  | `l03_three_limb_system`       | Reuses the unchanged L03 LH snare line over a changed fixed cycle: quarter kick plus closed hat on 1&, 2, 3& and 4, with hat attacks away from every kick quarter.                               |
| `l04_phrase_pedal_consolidation` | consolidation / `system-coordination-pyramid`      | `l04_pedal_foot_independence` | Eight-bar phrase: bars 1–4 repeat the parent two-bar cycle; bars 5–8 change kick omissions and pedal placement, keeping separated and simultaneous RF/LF decisions under the stable hand system. |

Stage-6 assignments are ordered first teaching then consolidation/application:
`w06`, `l03`, `l04_reading_foot_transfer`, `l04_pedal_foot_independence`,
`l04_changed_cycle_reading`, `l04_phrase_pedal_consolidation`, `w07`, `w08`,
`l03_three_limb_system_offbeat`. L03's pre-existing nested-cycle revisit is
moved to a spaced stage-7 return (`stage-7-l03-nested-cycles`) because a
stage-6 revisit cannot have a stage-6 primary under the programme rule that a
revisit must follow its primary stage. The G04 groove-recovery revisit stays
in stage 6 as a return after stage 5.

The stage-6 exit task is `l04_phrase_pedal_consolidation`, an independent
eight-bar RF/LF phrase distinct from the W08 pyramid routine and the W12
warm-up. Equipment guidance: `l04_reading_foot_transfer` requires the kit plus
bass-drum pedal and offers a practice pad plus hi-hat pedal for the foot
reading line; `l04_pedal_foot_independence` and
`l04_phrase_pedal_consolidation` require the hi-hat pedal and offer a
practice-pad fallback that states a hands-only pad cannot evidence separated
or simultaneous foot attacks. No fallback silently substitutes kit evidence.

## Evidence and focused checks

`web/tests/exercise_independent_foot_systems.rs` reconstructs all four studies
from the musical brief, compares the parsed event sets and profile events,
checks every RF/LF/LH/RH assignment, checks both pedal-only and simultaneous
foot attacks, checks equipment and pad guidance, verifies the stage-map
publication order and revisits, and rejects mutations that collapse the new LF
pedal onto an existing RF kick rhythm, move a pedal event to a hand limb, or
drop pedal-only attacks from the MIDI evidence.

```sh
cargo test -p rudiment-web --locked --test exercise_independent_foot_systems
cargo test -p rudiment-web --locked --bin rudiment-web stage_programme
cargo test -p rudiment-web --locked --test stage_map
```

Expected in this checkout: `exercise_independent_foot_systems` 1 passed;
`stage_programme` 15 passed; `stage_map` 4 passed. The stage-map markdown is
regenerated with
`UPDATE_STAGE_MAP=1 cargo test -p rudiment-web --locked --test stage_map`.
