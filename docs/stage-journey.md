# Zero to Hero published stages 0–3 (Z03a, #718)

The existing Learning Paths overview now shows a **Zero to Hero** card after
the five focused paths. Its Continue button opens the published route through
the same roadmap dialog, library loader, result context, automatic advancement
and persisted active-pathway settings as the focused paths. The five focused
paths in `learning_paths()` are unchanged.

## Published route

Stages 0–3 resolve from Z01 through Z02:

| Stage | Title | Primary occurrences | Named outcomes |
| ---: | --- | ---: | --- |
| 0 | Pulse | 1 | even quarter-note pulse (F01) |
| 1 | Subdivisions | 13 | eighths, triplets, sixteenths, doubles, transitions |
| 2 | Rests and feet | 14 | counting rests/offbeats, quarter-kick anchor, limb reading |
| 3 | Backbeat | 9 | quarter/eighth backbeat, kick variation, ghost dynamics |

The route has 38 occurrence steps: 37 distinct primary IDs plus one explicit
return, `stage-3-f07-foot-anchor-return` (F07 revisited in stage 3 with the
documented changed demand of holding the foot anchor while counting the
backbeat). It uses three prepared stage-1 PAS entries (PAS01, PAS04, PAS06),
not a PAS sweep. No held-out assessment (`s04_eighth_displacement_assessment`),
optional warm-up, unseen form or future stage 4–10 occurrence enters the
published route.

## Evidence and flow coverage

Focused Rust tests cover:

- golden occurrence order, objectives, stage evidence, equipment cases and
  no forced PAS sweep;
- no unseen forms, orphan prerequisites, skipped gaps, duplicate mastery or
  revisits counted as new primary coverage;
- fresh history (F01 suggested start), partly mastered from Foundations
  (shared three-gold completion and next step), first launch, direct-launch
  skip without a fake attempt, pad-only and full-kit histories (documented
  fallback vs full kit), reload through the persisted active-pathway setting,
  and the end of the available prefix (no next step, stage 4 out of
  navigation).

```sh
cargo test -p rudiment-web --locked --bin rudiment-web stage_programme
```

Expected: 11 passed (Z02 tests plus the two Z03a golden/flow tests).
