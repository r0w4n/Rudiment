# Issue #379 — infinite-loop expected-state WASM footprint

Track (a) measurement for [issue #379](https://github.com/r0w4n/Rudiment/issues/379),
following the allocation procedure documented in
[`runtime-degradation-investigation-348-evidence.md`](../runtime-degradation-investigation-348-evidence.md)
(`alloc` mode). This records the reproducible browser measurement requested in
the PR review; it does not change the scoring semantics.

## Environment

- PR head `b758ad7ccdae72d78448e92eca35e537c99da7ea` plus the track (a) change,
  production `dist/` built with `npm run build`.
- Linux x86_64 (Azure runner); Google Chrome 158.0.8127.88 headless,
  1440×900; Playwright 1.65.0; Node 22.23.5; Rust 1.99.1.
- The original #348 baseline was measured on an Apple M4 / macOS 26.6.2 with the
  same Chrome 158 family. WASM linear memory is page-granular Rust heap, so the
  byte counts are comparable, but this is a different OS/architecture and the
  numbers below are the current-run observation.

## Procedure

1. Serve the production `dist/` with `python3 -m http.server`.
2. Inject a Playwright `addInitScript` before application scripts that wraps
   `WebAssembly.instantiate` and `WebAssembly.instantiateStreaming`, stores
   `instance.exports.memory` from the imported module, and skips onboarding
   (`rudiment-onboarding-skipped`).
3. Load the `medium` (or `dense`) performance fixture from the bundled library,
   set count-in to 0, select `∞ LOOPS`, start practice, wait for the run to be
   active and the beat to advance, then wait ~3 s.
4. Read `memory.buffer.byteLength` (the same capture the #348 harness used).
5. Repeat with `1 LOOP` as the control, and repeat the whole run for `dense`.

The measurement script is a scratch diagnostic outside the repository; the
procedure above and the captured numbers are the committed evidence.

## Results

Values are `memory.buffer.byteLength` in decimal MB (bytes in parentheses).

| Fixture | Loops | #348 baseline | Current | Reduction | Target | Target met |
| --- | --- | --- | --- | --- | --- | --- |
| medium | 1 (control) | 2.4 MB | 2.42 MB (2,424,832) | — | — | — |
| medium | ∞ | 53.6 MB | 29.56 MB (29,556,736) | 44.9% | ≤ 20 MB | **No** |
| dense | 1 (control) | 3.7 MB | 3.87 MB (3,866,624) | — | — | — |
| dense | ∞ | 293 MB | 154.60 MB (154,599,424) | 47.2% | ≤ 100 MB | **No** |

The controls match the documented fixed cost (about 2.4 MB / 3.7 MB), so the
infinite-loop delta is the expected-state allocation: about 27.1 MB for
`medium` and 150.7 MB for `dense`.

## Follow-up revision

After the measurement above, the expected-state representation was compacted
further: continuous runs now materialise a [`ScoringHit`](../../crates/core/src/practice.rs)
with a shared source identity plus an integer loop tag (the presentation id is
formatted only when a result is produced), only scoring-relevant fields, and a
single confirmed-result store instead of a second `HitResult` log. The numbers
in the table therefore describe an earlier head, not the current one.

Re-measurement with the procedure above is still required before claiming the
`medium ≤ 20 MB` / `dense ≤ 100 MB` targets; it was not run in this revision
environment. The compact representation removes the per-loop heap id and the
large notation-only fields per note, so a substantial further reduction is
expected, but that expectation is not a measurement.

## Outcome

The footprint is materially reduced (about 45–47%) against the documented
baseline, but the track (a) targets of ≤ 20 MB (`medium`) and ≤ 100 MB (`dense`)
are **not met** by the current change. The remaining allocation is the single
shared `ExpectedHit` sequence (including one heap `String` id per looped note),
compact per-note scorer state, the per-instrument index and pointer-sized result
slots. Reaching the targets requires the remaining track (a) items from the
issue (compact stable identity instead of formatted per-loop ids, and removing
the duplicated confirmed-log slot) or track (b) lazy chunk expansion.
