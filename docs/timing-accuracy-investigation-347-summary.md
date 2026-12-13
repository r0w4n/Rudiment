# Timing accuracy investigation (issue 347) — executive summary

Investigation only, at source revision `7b0a067dcc3997b02fa0d90a01bf54fd571e2aca`
on Apple M4 / macOS 26.6.2 / headless Chrome 158.0.8127.109. Full evidence and
reproduction are in [the technical report](timing-accuracy-investigation-347.md)
and [evidence appendix](timing-accuracy-investigation-347-evidence.md).

## 1. Is the metronome, scoring engine and playhead accurately synchronised?

**Partly.** The design has one authoritative musical clock (Tone.Transport on
the Web Audio thread), audio-thread click scheduling and event-time scoring.
Those are sound. But the **scoring origin is pinned once at run start from a
clock projection that is not yet usable**, and it is never reconciled with the
correlation the playhead uses.

New measurements on this host:

- The native output correlation became usable **20.4–21.6 ms after the first
  metronome source started**; before that the timestamp pair was `{0, 0}` and
  output latency was zero.
- The stored first click was **33–38 ms early** cold without count-in,
  **20–40 ms** cold with count-in, and **within 0.27 ms** warm.
- A correctly stamped hit dispatched at the true audible time scored
  **Good with +27 to +41 ms error** instead of Perfect (one at exactly +20 ms stayed Perfect at the inclusive boundary). Warm runs scored
  Perfect at 0 ms (8/8).
- Pause/resume re-pins the origin and left **+1 to +5 ms** residual.

The playhead itself can remain correct because it uses the current correlation;
the inconsistency is between scoring expectations and the audible grid.

## 2. What was wrong in the earlier investigation?

Two conclusions were corrected:

1. **Delivery inequality.** The event time uses signed calibration `C`, but the
   watermark clamps it to `max(C, 0)`. The rejection condition is
   `T − E > G + max(C, 0) − C` (32 ms for `C ≥ 0`, `32 + |C|` for `C < 0`), not
   "calibration cancels". The core harness measured 77 ms at `C = −45`, 64 ms at
   `C = −32`, and 32 ms at `C = 0` or `+45`.
2. **Generator retention.** The #366 reproduction generators *are* committed in
   `docs/timing-sensitive-browser-test-independent-validation-evidence.md`
   (`rudiment-independent-clock.py`, `rudiment-independent-generate.py`,
   `rudiment-independent-load.py`). The earlier claim that they were not
   retained was wrong.

## 3. Confirmed defects

| Defect | Root cause | Measured impact | Confidence |
|---|---|---|---|
| Cold-start scoring-origin bias (F1) | `runPerformance` pinned from the fallback during the ~21 ms before `getOutputTimestamp()` is usable; never reconciled | 20–41 ms hit error cold (most 27–41 ms); on-time hits become Good; persists for the run | High |
| Delivery-limit contract and fail-closed abort (F2) | Backlog beyond the watermark; negative calibration tightens the limit; a cold origin error loosens it | 32 ms accepted / 64 ms stops when warm; 64 ms accepted cold; 150 ms stops | High mechanism, low incidence |
| Cold calibration contamination (F4) | Cue times projected with the same cold `perfAt` | +6 to +12 ms added to the saved offset; warm calibration exact | High |

## 4. Root causes

- **F1:** one-shot origin pinning before clock correlation availability, with no
  re-anchor. The scoring path (`crates/core/src/lib.rs:1029`) and the playhead
  path (`web/js/bridge.js:238-244`) then use different estimates of the same
  audio time.
- **F2:** the watermark clamps calibration (`web/src/main.rs:5727-5732`) while
  the event subtracts it signed (`:6920`). The app deliberately stops rather
  than reopen settled notes (`:5791-5799`).
- **F4:** calibration cue projection shares the origin's projection function
  (`web/js/bridge.js:1399`), so it inherits the same startup error.

## 5. What remains unverified?

- Physical pad/audio/display/human latency: no hardware, interface, iPad or
  camera in this environment (F7).
- Playhead loop-wrap monotonicity and sustained contention (F6); sustained
  load, frame pacing and long-session behaviour belong to #348. A short load
  comparison (evidence §6.9) showed 16–19 ms dispatch lateness at ≈50% occupancy
  with all hits still Perfect, but it is not a sustained-load measurement.
- Tempo-change residual: ≈10 ms over a pause/resume control, small sample
  (F3, plausible risk).
- Device/audio-route change effects on calibration; iPad/Safari MIDI timestamp
  domains.
- Whether a different tempo changes the cold-start error magnitude.

## 6. What should be fixed first?

1. **P1:** Re-anchor the scoring origin when the output correlation becomes
   usable, with explicit run/iteration provenance and tests. No universal offset,
   no startup sleep.
2. **P1:** Document and test the corrected delivery contract
   (`G + max(C,0) − C`); decide a non-fatal policy for delayed on-time events
   that never reopens settled notes.
3. **P2:** Prevent cold calibration from saving a clock-contaminated offset; bind
   calibration to device/route identity.
4. **P2:** Playhead loop-wrap/contention tests using #348's pacing evidence.
5. **P2:** Physical loopback and iPad/Safari campaigns.

## 7. Dependency on #348

#347 owns timing correctness, clock architecture, calibration and scoring
contracts. #348 owns deterioration over time, memory/GC, resource lifecycle and
sustained runtime performance. This audit reused #348's host-level constraint
(no browser diagnostics while its soak was running) and does not duplicate its
soak, heap profiling or lifecycle audit. #348's pacing measurements should feed
F6; #347's cold-origin and delivery findings are independent of long-session
degradation. Shared metric definitions: origin error, signed hit bias, p95/p99,
delivery backlog, frame interval. Both investigations inherit the same physical
limitations.

## 8. New experiments vs inherited evidence

| Source | Used for |
|---|---|
| **New in this audit** | 16 cold/warm origin runs, 4 C2-usability runs, 16 app delivery runs, external core delivery matrix, 91-row controlled-hits baseline (7 BPM/subdivision conditions × 13 offset/jitter/drift/outlier scenarios × 300 hits), 16 calibration runs, 8 tempo/pause runs, 4 playhead regressions, full core suite, calibration unit suite |
| **Inherited from #366** | Prior cold/warm magnitudes (58.6–61.4 ms), the 150 ms delivery observation, target-test matrix, minimal workload table, reproduction generators |
| **Inherited from #75** | Correlation/fallback residual, rAF delay, presented-vs-callback playhead position |
| **Inherited from #348** | Host-level methodology constraint only; no performance numbers are claimed here |

## 9. Acceptance-criteria matrix

Status is `Met`, `Met (software)` for requirements whose hardware/performance
portion is explicitly unverified, or `Not executed`.

| # | Requirement (issue #347) | Status | Evidence |
|---:|---|---|---|
| 1 | Source-backed clock/transport map and timing pathways with file/function/line references at the audited SHA | Met | Report §2 (C1–C8), §3.1–3.5; evidence §3 |
| 2 | Reproducible measurements, raw/summarised data, commands and environment; measured vs simulated vs inferred separated | Met (software) | Report §5–6; evidence §1–2, §4, §6–8, §10; hardware measurements explicitly unverified |
| 2b | Reproducible controlled-hits baseline across BPM/subdivisions with injected offsets/jitter, reporting signed bias, median, p95/p99, max, drift, sample counts and missed/misclassified events | Met for the core-level baseline and a short browser load case; sustained load owned by #348 | Evidence §6.8: 7 conditions × 13 scenarios × 300 hits; exact zero-error baseline, exact offset recovery, jitter p95 28.7 ms at ±30, ±2 ms/min drift recovered exactly, outlier miss/extra recorded. §6.9: ≈50% main-thread occupancy, 16–19 ms dispatch lateness, 18/18 hits Perfect at 0 ms error |
| 3 | Each finding includes severity, evidence, reproduction, impact, confidence, root cause, remediation/verification | Met | Report §9 |
| 4 | Existing strengths as well as defects; confirmed / plausible / unverified classified separately | Met | Report §1, §9 (F8 strength; F1/F2/F4/F5/F10 confirmed; F3/F9 plausible; F6/F7 unverified) |
| 5 | Prioritised follow-up issues and a proposed timing specification/regression plan; no speculative fixes applied | Met | Report §10, §11, §13; diff is documentation only |
| 6 | Standalone report with evidence and test instructions; limitations and unanswered questions recorded | Met | Report §12–15; evidence §8–10 |
| 7 | Independently reproduce or explicitly qualify cold/warm discrepancy and delayed delivery; root causes, code paths, contracts, regression tests | Met | Report §6.1–6.2; evidence §6.1–6.4; cold/warm reproduced on this host |
| 8 | Retain diagnostic source, raw evidence and execution ledger; classify internal inconsistency, physical latency and user impact | Met | Evidence §2, §6–8; generators retained in the #366 appendix plus measurement core in evidence §8 |
| 9 | Recommend scoped remediation only after evidence; do not modify production behaviour or scoring tolerances | Met | Report §13; no source or threshold change |
| 10 | Commit report and appendix under `docs/` with issue-specific filenames; do not overwrite #341/#366/#348 artifacts; documentation/evidence only; record unperformed tests without claiming they passed | Met | `docs/timing-accuracy-investigation-347.md`, `-evidence.md`, `-summary.md`; evidence §9 |
| 11 | Investigation only: no production code, dependency, threshold or unrelated refactoring changes | Met | `git diff --stat` against main shows only the #347 documents |

## 10. Limitations

All new measurements are internal software observations in headless Chrome with
synthetic MIDI, except the controlled-hits baseline, which is a deterministic
core-level harness. They are not physical latency, audible onset or display
measurements. The cold-start magnitude is session-dependent (33–38 ms here vs
58.6–61.4 ms in #366), so it must not become a universal constant. The baseline
has 300 samples per condition but no main-thread load (a short load case is in
evidence §6.9); the browser measurements have four samples per condition (two for the app delivery matrix) and support
the mechanism and the contract, not precise tail statistics. iPad/Safari, real
hardware and long-session behaviour remain unverified.
