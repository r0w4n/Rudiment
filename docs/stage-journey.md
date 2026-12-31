# Zero to Hero curated playlist (issue #820)

Zero to Hero is now a plain curated playlist like Foundations. It remains the
first Learning Paths card and keeps the stable pathway ID
`zero-to-hero-stages`, so existing progress, best gold stars, active-pathway
settings and Continue behaviour resolve as before.

## Layout

- `web/src/learning_paths/zero_to_hero.rs` freezes the former stage-programme
  learner-visible order (stages 0–10 occurrences) as `ZERO_TO_HERO_ORDER`,
  with take-count stage headings.
- The plain curated model does not support repeated IDs in one list, so the
  nine revisit occurrences collapse to their first occurrence. The four
  held-out assessment probes become ordinary steps at the end under an
  Assessment probes heading.
- The playlist has 123 steps: 119 distinct teaching steps plus 4 assessment
  probes. Stage take-counts are 1, 13, 14, 9, 46, 7, 9, 6, 7, 4, 3, 4.
- `stage_programme.rs` is no longer compiled or referenced, and `stage_map.json`,
  `StageProgrammeBinding` and the programme-only stage-map UI are deleted.
  The retired `stage_programme.rs` source is moved to
  `vendor/stage_programme.rs` and deleted in the immediate follow-up so the
  peer reviewer can fetch the diff (GitHub omits patches above its per-file
  line limit). `pathway_ui.rs` uses the shared roadmap rendering for Zero to
  Hero exactly as it does for Foundations.
- Exercise content, bands, tempos and MIDI files are unchanged.

## Verification

```sh
cargo test -p rudiment-web --locked --bin rudiment-web learning_paths
node --test tests/unit/test-coverage-policy.test.mjs
```

Focused browser coverage lives in `tests/e2e/learning-paths.spec.ts` and
`tests/e2e/modal-shell.spec.ts`; the programme-only `stage-map.spec.ts` and
`stage_map` Rust test were removed with the stage programme.
