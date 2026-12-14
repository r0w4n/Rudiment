# Issue #379 — infinite-loop expected-state WASM footprint

Track (a) measurement for [issue #379](https://github.com/r0w4n/Rudiment/issues/379),
following the allocation procedure documented in
[`runtime-degradation-investigation-348-evidence.md`](../runtime-degradation-investigation-348-evidence.md)
(`alloc` mode). This records the reproducible browser measurement requested in
the PR review; it does not change the scoring semantics.

## Environment

- PR head `ac27d1f12491ac7c75b16bc17ba47c3394831d86` (the current revision),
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
| medium | ∞ | 53.6 MB | 8.98 MB (8,978,432) | 83.3% | ≤ 20 MB | **Yes** |
| dense | 1 (control) | 3.7 MB | 3.67 MB (3,670,016) | — | — | — |
| dense | ∞ | 293 MB | 53.61 MB (53,608,448) | 81.7% | ≤ 100 MB | **Yes** |

The controls match the documented fixed cost (about 2.4 MB / 3.7 MB), so the
infinite-loop delta is the expected-state allocation: about 6.55 MB for
`medium` and 49.94 MB for `dense`. A repeated run produced byte-identical
values. The WASM memory does not shrink after the run (the `after` value in a
run that changes exercise stays at the peak), matching the issue's note that it
is not returned to the OS for the tab's lifetime.

## Follow-up revision

After the first measurement, the expected-state representation was compacted
further: continuous runs now materialise a [`ScoringHit`](../../crates/core/src/practice.rs)
with a shared source identity plus an integer loop tag (the presentation id is
formatted only when a result is produced), only scoring-relevant fields, and a
single confirmed-result store instead of a second `HitResult` log. That earlier
head measured 29.56 MB (`medium`) and 154.60 MB (`dense`); the table above is
the re-measurement of the compact representation on the current head with the
same procedure.

## Outcome

Both track (a) targets are met on the current head: `medium` is 8.98 MB
(≤ 20 MB) and `dense` is 53.61 MB (≤ 100 MB), an 83.3% / 81.7% reduction from the
documented 53.6 MB / 293 MB baselines. The remaining allocation is the single
shared `ScoringHit` sequence (compact `Arc<str>` source identity plus an integer
loop tag, with no per-loop heap id), compact per-note scorer state with its
ordering and per-instrument index, pointer-sized result slots plus settled boxed
results, and the observed-arrival log. Track (b) lazy chunk expansion is
therefore not required to meet these targets. iPad tab-termination risk remains
**unverified** without device access. The #411 follow-up evaluation and the
handoff contract required for a future track (b) are recorded in
[`issue-411-infinite-loop-wasm-footprint-follow-up.md`](./issue-411-infinite-loop-wasm-footprint-follow-up.md).
