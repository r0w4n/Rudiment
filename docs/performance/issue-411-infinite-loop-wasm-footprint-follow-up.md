# Issue #411 — infinite-loop WASM footprint follow-up

Follow-up to [issue #379](https://github.com/r0w4n/Rudiment/issues/379) and
[PR #398](https://github.com/r0w4n/Rudiment/pull/398), part of the consolidated
remediation programme #372. This record closes the follow-up against the
already-merged track (a) work and evaluates track (b).

## Track (a) status

Track (a) landed in #398 and is present on the base commit of this work:

- one shared `ScoringHit` sequence with a compact `ExpectedId`
  (`Arc<str>` source identity plus an integer loop tag); the historical
  `"{source}-loop{n}"` presentation string is formatted only when a result or
  presentation value is produced,
- per-note scorer state holding only scoring-relevant fields,
- pointer-sized result slots plus settled boxed results, and a single
  confirmed-result store instead of a second `HitResult` log.

The alloc-procedure measurement recorded in
[`issue-379-infinite-loop-wasm-footprint.md`](./issue-379-infinite-loop-wasm-footprint.md)
on the merged head is:

| Fixture | Loops | Baseline | Measured | Target | Target met |
| --- | --- | --- | --- | --- | --- |
| medium | ∞ | 53.6 MB | 8.98 MB | ≤ 20 MB | **Yes** |
| dense | ∞ | 293 MB | 53.61 MB | ≤ 100 MB | **Yes** |

Both targets are met (83.3% / 81.7% reduction). The controls (2.42 MB and
3.67 MB for one loop) show the fixed cost, so the infinite-loop delta is the
expected-state allocation. The measurement procedure (production `dist/`,
`python3 -m http.server`, Playwright `addInitScript` wrapping
`WebAssembly.instantiate`, the `medium`/`dense` performance fixtures, count-in
0, `∞ LOOPS`, and `memory.buffer.byteLength` after the run is active) is
documented in the #379 record and is not re-run here.

## Track (b) evaluation

Track (b) is **not required to meet the #379/#411 targets** and was not
changed by this follow-up. The reasons:

- The measured footprint is already inside both targets with a wide margin, so
  a chunk-size or lazy-extension change would add musical-boundary risk for no
  acceptance-criteria benefit.
- The current continuous path schedules a bounded chunk
  (`CONTINUOUS_LOOP_CHUNK = 240`) and, when the chunk completes, relaunches the
  next chunk from the continuous branch of the done callback with
  `continuation = false`. That is a transport restart at the chunk boundary,
  not a seamless adoption. Reducing the chunk without first moving the
  relaunch to the pre-boundary handoff would make the restart audible more
  often and could drop a click at the boundary.
- A seamless track (b) therefore depends on the handoff contract below, which
  is a separate, transport-sensitive change.

### Handoff contract required for a future track (b)

A future lazy chunk extension must preserve all of the following:

1. **Same transport.** The successor chunk is launched from the existing
   pre-boundary handoff (`continuationCandidate` + `onHandoff` in
   `web/js/bridge.js`), with `continuation = true`, so it adopts the running
   `Tone.Transport` instead of stopping and restarting it. No count-in is
   scheduled for an adopted run.
2. **Continuous click grid.** The successor transfers ownership of the click
   repeat and continues the grid from the first step after the adopted
   look-ahead horizon, so no grid step is clicked twice or dropped. The
   boundary is a transport boundary, not a musical completion.
3. **Stable, unique identity.** The loop tag of the successor's expected hits
   continues from the previous chunk's last tag (a loop-tag base), so
   `presentation_id()` stays unique and round-trips exactly across chunk
   boundaries. Resetting the tag to 1 per chunk would duplicate ids.
4. **Continuous scoring.** The scorer and its confirmed ledger cross the
   boundary (or drain on the successor's frames) rather than being dropped;
   boundary hits are routed to the attempt that owns them and settled results
   stay byte-identical to a single long run.
5. **No duplicate state.** Expected-hit expansion, scheduling and repetition
   stay in the existing practice-execution engine; the extension only asks for
   the next chunk, it does not add a second scheduler or clock.

Until that contract is implemented and tested, the 240-loop chunk remains the
safe bounded behaviour.

## Acceptance criteria

- [x] Medium ≤ 20 MB and dense ≤ 100 MB, recorded in `docs/performance/`.
- [x] Scoring semantics preserved: this follow-up changes no code or id
  representation, so the existing loop/handoff/presentation coverage is
  unchanged and runs in PR CI.
- [x] No track (b) change was made, so no new boundary behaviour is claimed.
  The restart at the current chunk boundary is documented above rather than
  presented as seamless.
- [ ] iPad tab-termination risk: **unverified** without device access, as in
  #379.

## Validation

Focused Rust regression:
`cargo test -p rudiment-core --locked continuous_transport_chunks_are_bounded_but_never_complete`
passes. The browser alloc measurement and the full browser/handoff suites are
deferred to PR CI; they were not run in this environment.
