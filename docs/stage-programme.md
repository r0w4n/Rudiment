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
- Published prefix: stages 0–7 are playable; stages 8–10 remain in the
  definition as future stages and stay out of navigation. Z05a (#725) registers
  the stage 8 6/8 compound-meter studies, but stage 8 stays unpublished and
  gapped until swing repertoire exists.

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
- Remount/resume recomputes deterministically from shared history, including
  records originally earned through the five focused paths.

## Focused check

```sh
cargo test -p rudiment-web --locked --bin rudiment-web stage_programme
```

Expected: 15 passed (includes Z04a stage 4, Z04b stage 5, Z04d stage 6 and Z04e stage 7 golden order and flow coverage). Five focused-path golden fingerprints and history
compatibility, all seven skill tags, equipment filtering, validation failures,
malformed mapping rows, placement fallback and direct-launch override are
covered.
