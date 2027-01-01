# Matched assessment probes (Z06a, #729)

The probe bank is authored, fixed MIDI with structured profiles. Probes are
`role: assessment` with an explicit `assessment_reference` and are held out from
teaching sequences, prerequisite chains, recommendations, focused paths, stage
primary/outcome denominators and normal library browsing. They remain in the
versioned manifest so placement and Coach evidence can inspect them. Saved
history is preserved; exposure is derived as `Unseen`, `Known` or `Uncertain`
and is not earned stage progress.

## Current bank

| Probe                                      | Reference                           | Stage | Outcome family              | Bars | Attacks | Reading | Offbeat reading | Reading rests | Simultaneous events / max limbs | Velocity profile |
| ------------------------------------------ | ----------------------------------- | ----- | --------------------------- | ---: | ------: | ------: | --------------: | ------------: | ------------------------------- | ---------------- |
| `s01_pulse_omission_assessment`            | `s01_on_beat_omission`              | 2     | on-beat omission reading    |    4 |      14 |      14 |               0 |             2 | 0 / 1                           | 80               |
| `g03_backbeat_ghost_control_assessment`    | `g03_ghost_groove_1and`             | 3     | ghost-note groove dynamics  |    8 |     104 |      24 |               8 |             0 | 80 / 2                          | 45, 80, 90       |
| `l04_independent_foot_transfer_assessment` | `l04_pedal_foot_independence`       | 6     | independent foot systems    |    4 |      46 |      14 |               0 |             2 | 42 / 4                          | 80, 90           |
| `s04_eighth_displacement_assessment`       | `s04_eighth_displacement_placement` | 4     | eighth-displacement reading |    4 |      16 |      16 |               4 |             4 | 0 / 1                           | 80               |

Each row matches its reference on every exact count above, on fixed system and
dimensions, and on total difficulty within 10.0. Peak attacks per beat, peak
attacks per bar and bar-density range stay within ±1. Reading fingerprints are
novel (including S04, compared with its reference and shared parent). S04's
assessment bars 2 and 4 match reference bars 1 and 3 relative to parent
`s03_isolated_offbeat_placement`: each paired bar removes quarter-note beat 3
and adds the `3&` offbeat.

## Reproducible checks

`cargo test -p rudiment-web --locked --test matched_probes` reparses the
literal MIDI, reconciles every probe profile with the parsed onsets/velocities,
and runs `matched_assessment` for:

- exact equal-demand reports for all four probes with zero violations;
- the S04 paired bar-region comparison and rejection of a wrong region pairing;
- rejection of a copied reading line (`CopiedReadingLine`);
- rejection of a materially harder mutation (extra attacks/offbeats) and of a
  clustering mutation beyond ±1 with unchanged counts;
- exclusion from teaching, prerequisite and recommendation sequences, manifest
  prerequisites, ordinary routes and stage primary evidence, and preservation
  of completed progress when probe attempts are present in history;
- `Unseen` / `Known` / `Uncertain` exposure classification, including stale and
  blank-ID/hash history;
- manifest hash/note-count/equipment/prerequisite checks and assessment-only
  exclusion from normal browsing (127 manifest entries, 123 browsable).

S04 and the three probes stay `held_out_probe` assignments under the
`matched-assessment-probes` special case. They do not appear in the Zero to
Hero teaching playlist (119 steps); the historical stage-programme snapshot
had 128 route occurrences, 119 primary IDs and 9 revisits.
