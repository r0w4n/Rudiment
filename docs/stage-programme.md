# Interleaved stage programme (Z02, #717)

`web/src/stage_programme.rs` is the pure Rust domain layer for the zero-to-hero
stage programme. It is bound from the canonical `PoolView` through
`StageProgrammeBinding` (`zero-to-hero-stages`, version 1) and resolves through
`PathStep`, which now carries stable `stage_key`, `occurrence_key`, `role`,
`intended_skill` and `revisit_objective` fields. It adds no second catalogue,
progress ledger or scoring engine.

## Definition and resolution

- Source: the Z01 mapping `web/public/exercises/rudiments/stage-map.json`.
- Stable occurrence keys: `stage-{stage}-{canonical_id}` for primary
  occurrences and the explicit Z01 `occurrence_key` for revisits.
- Roles: first teaching, consolidation/application and explicit revisit.
- Intended skill: the dominant weight in the canonical authored skill tags;
  never inferred from limb identity or sight-reading.
- Prerequisites: ordered canonical learner prerequisites from metadata and the
  authoring profile learner prerequisite.
- Published prefix: stages 0–10 are playable. Z05a (#725) added the stage 8
  6/8 compound-meter studies, Z05b (#726) added the swing ride family and
  published stage 8, Z05c (#727) added the stage 9 comping studies with
  returns to reading and control tasks and published stage 9, and Z05d (#728)
  added three 16-bar integrated performances and published stage 10. Stage 8
  completion requires both `compound-meter` and `swing-repertoire` evidence;
  stage 9 requires both `comping-chart` and `coordination-song-form` evidence;
  stage 10 requires `integrated-ensemble-performance` evidence. The complete
  endpoint is an advanced fixed-study performance and does not claim
  improvisation, musical interaction or professional proficiency.
  Direct-launch override remains available.

Validation rejects wrong versions, duplicate stage/occurrence keys, non-contiguous
stages or publication, unknown exercise IDs, unreasoned duplicate IDs, revisits
without a primary occurrence or objective, assessment leakage (held-out probes
or profile-role assessments), unknown/forward prerequisites, prerequisite cycles,
and publication of an empty stage or an outcome with no eligible distinct ID.
Future stages above the prefix may stay empty/uncovered until publication
reaches them.

## Evidence and recommendations

- Completion reuses best-ever three-gold stars from the canonical saved history.
- Named stage outcomes are backed by distinct eligible canonical IDs from
  primary occurrences; global weighted skill mastery is reported separately and
  is never used as a stage average.
- Recommendation statuses cover no history, partial evidence, complete, skipped
  stage, unavailable equipment and insufficient data. Reasons, next steps,
  equipment alternatives and separate tempo/context advice are returned.
- Equipment gates are advisory; documented fallbacks are honoured and direct
  launch/override never fabricates an attempt or completion.
- Read-only assessment/Coach evidence can be supplied for later placement; its
  absence falls back to saved history and its presence never writes progress.
- Four matched assessment probes (#729) are held out from ordinary routes,
  primary denominators, focused paths and normal browsing; prior probe results
  are preserved as exposure only (`Unseen`, `Known` or `Uncertain`).
- Remount/resume recomputes deterministically from shared history, including
  records originally earned through the five focused paths.

## Focused check

```sh
cargo test -p rudiment-web --locked --bin rudiment-web stage_programme
```

Expected: 19 passed (includes Z04a stage 4, Z04b stage 5, Z04d stage 6, Z04e stage 7, Z05b stage 8 golden order and outcome gate, Z05c stage 9 comping returns, equipment alternative, missing-outcome reason, bypass and shared history, and Z05d stage 10 full-route, interrupted-history, focused-path, incomplete-gear, bypass and honest end-state cover). Five focused-path golden fingerprints and history
compatibility, all seven skill tags, equipment filtering, validation failures,
malformed mapping rows, placement fallback and direct-launch override are
covered.
