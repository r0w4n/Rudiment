# Scoring-window investigation (issue 312)

Status: completed. Production scoring policy **v4 is retained**. No timing
window, matching policy, mastery rule or adaptive-precision policy changed. One
latent finalization defect around tempo retiming was proven and corrected.

The issue cites evidence R-04, SC-01 and F-37/F-38. Those reports are not
separate documents in this repository, so the investigation reproduced their
described categories directly against the current production code.

## Method

The authoritative engine is `IncrementalScorer` in
`crates/core/src/lib.rs`. The investigation compared it with an independent
test-only oracle that enumerates every order-preserving one-to-one assignment
(`reference_local_plan` / `reference_v4_assignments`) and applies the documented
v4 priorities directly, rather than sharing the engine's dynamic program.

Cases enumerated:

- Three expected notes at **50, 100 and 200 ms** spacing, with three observed
  hits drawn from a grid covering early, on-time and late arrivals.
- Three configurations: the default **20/60/100 ms** Perfect/Good/match
  windows, a tight **10/30/100 ms** configuration and a wide **40/60/100 ms**
  configuration.
- A **grace cluster** (flam): a grace stroke at 0 ms, its principal at 30 ms and
  a later note at 130 ms, exhaustively compared for three observed hits.
- Adaptive-precision context and projection behaviour in
  `crates/core/src/precision.rs`.

The comparison is on the per-expected-note observed timestamp, so a differing
assignment cannot hide behind an equal aggregate score.

## Findings

### 1. Timing windows and ordered assignment: no divergence reproduced

In every enumerated case the engine agreed with the independent oracle. This
covers inclusive boundaries, dense overlapping windows, configured Perfect/Good
values, and grace-cluster onsets. The existing exhaustive short-sequence and
randomized reference tests also pass. No defect was established for the local
assignment or window logic, so it was not changed.

### 2. "Frontier sacrifice" is intentional policy, not a defect

The documented ten-note counterexample is pinned by
`v4_score_first_locality_prefers_nine_perfect_hits_over_a_shifted_chain`: v4
keeps nine Perfect hits, one Miss and one Extra for a score of 85 instead of
shifting the chain to match ten lower-quality hits for 68. This is the
score-first policy in `scoring-policy-v4.md`, not a timing-window bug.
Replacing it would be a policy change requiring separate owner approval,
version/history evidence and measured musical correctness.

### 3. Grace notes are ordinary scored candidates

Grace strokes stay in the audible/scored timeline, so the engine treats them
like any other expected note. For adaptive precision this is deliberately
conservative: a 30 ms flam collapses the context cap to the Perfect-window
floor (20 ms), because the grace and principal really are ambiguous inside a
wider window. The new test
`grace_cluster_keeps_the_conservative_context_floor` records that behaviour.
Changing it would widen the practice window beyond the flam spacing and is not a
safe, evidence-backed correction.

### 4. Adaptive precision: no projection discrepancy reproduced

`project_judgement` never relabels a result beyond the configured canonical
match window, and the adaptive tolerance is clamped to
`[DEFAULT_PERFECT_MS, DEFAULT_MATCH_MS]`. Configured Perfect/Good values change
canonical classification, not the matching horizon. Hysteresis, the attempt
gate, tempo-change holding and the dense-material context cap continue to match
`docs/timing-precision-projection.md`. The new
`projection_stays_inside_the_configured_canonical_match_window` test pins the
inclusive boundary and the narrower-window case.

### 5. Proven defect: retime could skip an unconfirmed note

`IncrementalScorer::retime` re-sorted expected notes by their retimed targets
and then set the next-note cursor with `partition_point(confirmed)`. That
assumes confirmed notes still form a prefix. A retime moves only unconfirmed
targets, so an unconfirmed note can sort between two already-confirmed notes;
the binary partition can then land after it. The note is never finalized, its
`HitResult` is absent from the summary, and `unsettled_expected()` stays
non-zero even after `finish()`.

The regression test
`v4_retime_settles_every_unconfirmed_note_even_when_targets_reorder` failed
before the change (`summary.results.len()` was 7 for 8 expected notes) and
passes after it. The cursor now points at the first unconfirmed note in the
retimed order; confirmed entries encountered later are already no-ops. This is
an O(n) boundary operation, not a per-hit cost, and changes no assignment,
window or policy. The current web tempo-change path preserves elapsed history,
so the reordering is not known to be reachable from the UI today; the public
engine API is nevertheless incorrect and is now covered.

## Recommendation

Retain v4 unchanged as the scoring policy. Keep the added exhaustive reference,
grace and precision-projection tests as the evidence for this investigation.
Close the issue after this change. Reopen only with concrete evidence of a
timing-window defect, and treat any matching, grace-window or adaptive-precision
policy change as a separately approved versioned decision.

## Validation

Run locally against this checkout:

```sh
cargo test -p rudiment-core --locked v4_
cargo test -p rudiment-core --locked precision::tests
cargo test -p rudiment-core --locked
cargo fmt --all -- --check
```

All passed. Browser, accessibility and performance suites were not run here;
they are deferred to pull-request CI. The only production-code change is the
retime cursor update, which has no per-hit or real-time cost.
