# Playhead clock projection: measurement and remediation (issue 75)

Follow-up to closed #35, #40 and #42, tracing findings F14/F15: the notation
playhead is positioned in the transport animation-frame callback, and both the
callback-delay discontinuities and the output-timestamp correlation behind that
projection needed to be measured before any change. This document records the
comparison, the decision, the remediation and its verification.

## Method

- The production projection was compared against its own alternative sampling
  basis inside a **single run**, so both numbers share one exercise, one device
  and one clock: the trace records `green_x` (the presented projection) and
  `callback_sample_x` (what the former callback-time sampling would have
  presented on the same frame), plus the projection inputs per frame.
- Instrumentation reuses the existing opt-in playhead-debug comparison channel
  (`?playhead-debug=1`, `window.rudiment.playheadDebugSnapshot()` /
  `playheadDebugCsv()`); no new measurement framework was introduced and no
  existing performance metric was recreated.
- Environment: Linux x64 GitHub Actions runner, Node 22, headless Chromium 158
  (Playwright `desktop-chrome`, 1440×900), fresh production build, Notation
  view, 80 BPM, count-in 0, `?playhead-debug=1`, 360 mirrored frames
  (~6 s steady playback).

## Measurement record (before/after in one build)

Tone.Transport is the only clock in both bases; the two columns differ only in
where on the real-time axis the same transport is read.

| Quantity                                         | p50      | p95      | Max       |
| ------------------------------------------------ | -------- | -------- | --------- |
| Callback delay (`performance.now()` − rAF timestamp) | 0.70 ms | 1.00 ms | ~1 ms     |
| Presented vs callback-sampled displacement error | 0.26 px  | 0.38 px  | < 0.5 px  |
| Correlation residual (correlated output time − `currentTime − outputLatency` fallback) | 4.13 ms | 8.51 ms | ≈ 8.5 ms |
| Reference-overlay position error (known constant skew, see issue 73 record) | 7.54 px | 7.57 px | constant |

- Correlation source: 360/360 frames correlated
  (`AudioContext.getOutputTimestamp()` usable); **no fallback transition
  occurred on this desktop record**, and the forced-fallback recovery is
  covered by a dedicated browser test (below).
- Per-frame displacement speed (px/ms, quantised to whole pixels) is
  statistically indistinguishable between the two bases on this healthy desktop
  (both p50 ≈ 0.3757 px/ms): the change is visually a no-op where the callback
  is not delayed, exactly what a consistency fix should be.
- The residual column is the meaningful discontinuity budget: a correlation→
  fallback transition moves the projected output time by up to ~8.5 ms
  (~3 px at 80 BPM). With consistent rAF sampling that jump is now a one-frame
  bounded event recorded per frame (`green_output_residual_ms`), and the
  fallback/recovery test asserts the playhead neither stalls nor rewinds
  across it.

Interpretation: on this desktop record the callback-delay discontinuity is
bounded by ~1 ms and both sampling bases agree within a sub-pixel envelope, so
the beat-correlated judder reported on iPadOS remains unreproducible on desktop
(the issue 73 record already establishes this). What the measurement *does*
establish is that the presented position was previously a function of
callback scheduling: the closed #35 work itself documents callback batches
delaying the transport frame by more than a frame, and every millisecond of
that delay previously bent the sampled displacement. Projecting at the
animation frame's own timestamp removes that variable deterministically.

## Remediation (implemented)

`web/js/bridge.js`:

1. **Consistent rAF-timestamp projection.** The transport frame now projects
   the playhead (score overlay transform, presentation/highway beat) from the
   requestAnimationFrame callback's `timestamp` instead of callback-time
   `performance.now()`. Scoring, completion checks, `lastBeat` and the visual
   metronome keep sampling at callback time, so hit assessment, thresholds and
   the #74 metronome behaviour are unchanged bit-for-bit in their inputs.
   No second clock is introduced: both bases read the same Tone.Transport via
   the same `elapsedTransportBeats`/`outputTime` path; there is no smoothing,
   filtering or extrapolation beyond the existing output-time correlation.
2. **Correlation/residual/fallback instrumentation.** `audio.outputTime` now
   records which branch produced the output time (`correlated` vs
   `fallback`) and the residual between them; two field writes, gated to
   nothing when no run is active.
3. **Trace columns.** While the diagnostic channel is enabled, the production
   frame publishes its projection inputs and the trace gains six columns:
   `green_projection_ms`, `green_callback_delay_ms`, `green_output_source`
   (1 = correlated, 0 = fallback), `green_output_residual_ms`,
   `callback_sample_x` and `callback_sample_error`. Normal playback (diagnostic
   off) performs no extra transport reads for this beyond the one added
   projection read, which is the same `getTicksAtTime` arithmetic the frame
   already performed once.

## Verification

- `tests/e2e/playhead-projection.spec.ts` (new, 2 tests):
  - the presented projection is monotonic in the rAF timestamp, callback delay
    is bounded (p95 < 10 ms, max < 50 ms) and the presented vs callback-sampled
    error stays inside a non-growing envelope (no drift);
  - forcing `getOutputTimestamp()` to be unusable moves the projection to the
    context-time fallback, the playhead keeps advancing, and restoring the
    correlated timestamp recovers `green_output_source = 1` without a rewind.
- Existing focused suites on a fresh build: all 13 playhead-tagged tests in
  `tests/e2e/rudiment.spec.ts` + `tests/e2e/playhead-system-bounds.spec.ts`,
  including the opt-in diagnostic comparison, pause/resume/restart, compositing
  and even-spacing tests. `npm run qa:quick` (lint/format/Rust static) and the
  JS unit tests (`node --test tests/unit`) pass; see the PR body for the
  `perf:fast` outcome of the same job.
- `npm run perf:fast` on the changed build (fresh build, absolute budgets
  enforced): steady-playback pacing p95 1.000×/1.006×/1.003× refresh
  (`notation_metronome`/`notation_midi`/`highway_midi`), 0 missed frames, max
  position-residual delta 0.0027/0.0081/0.0172 beats — level with the issue 73
  pre-change desktop record (0.0045/0.0170/0.0239), so no drift or pacing
  regression was introduced.
- The hidden SVG playhead mirror, scoring, feedback and metronome rendering
  paths are untouched.

## Issue 382 follow-up: contention, consistency and delivery-contract coverage

- **Deterministic consistency analysis.** `analyzePlayheadConsistency` in
  `scripts/performance/frame-metrics.mjs` reduces per-frame
  `{intervalMs, beat, referenceBeat, transportBeat}` samples to three
  independent verdicts: loop-wrap monotonicity (a wrap is a near-whole-loop
  backward step; any other backward step beyond the documented 0.05-beat jitter
  clamp is a rewind), cumulative position error against the independent
  transport reference for both the production and reference projections, and
  recovery after a forced long task (the next three frames must return inside
  the tolerance). Frame pacing is summarised separately and never contributes
  to a correctness flag.
- **Fault-injection tests.** `tests/unit/frame-metrics.test.mjs` feeds the same
  analysis a healthy looped trace and deliberately broken projections: a
  mid-bar rewind, a projection that stays behind after a 95 ms long task, and a
  cumulative reference drift. Each broken trace is flagged by its own verdict;
  the matching healthy trace is not. No expectation depends on a worker count
  or a runner-specific refresh rate.
- **Real-element cumulative run.** The opt-in playhead-debug trace now records
  `green_beat` (the production mirror's `#playhead[data-beat]`), `blue_beat`
  (the reference projection) and `transport_beat` (the independent
  `currentAudioBeat` reference) per frame, plus the run's `loopBeats`.
  `tests/e2e/performance-correctness.spec.ts` starts one practice run at a fixed
  tempo, collects more than 100 usable frames and applies the same
  `analyzePlayheadConsistency` with that loop length: no production, reference,
  recovery or rewind fault. The identical real trace with the reference shifted
  by one beat after the midpoint must raise `referenceFault`, so the healthy
  verdict is discriminating rather than vacuous. This is the measurement the
  issue asked for; the unit traces remain its deterministic companion.
- **7.6-beat discrepancy.** It is **not reproducible** as production playhead
  drift with the measured bound. In the 60-minute soak (#348 §4.2) the
  production metronome offset, transport BPM and frame pacing stayed flat while
  the *reference overlay's own integrated projection* reached 7.6 beats and
  then reset to 1.5. The cumulative analysis above reproduces and flags exactly
  that failure mode for a reference that integrates away from the transport,
  while a consistent trace measures a bound below 0.001 beats in the unit
  window. The remaining device-side bound is the overlay's independent
  integration, not the production playhead.
- **T2 receipt-delay/calibration matrix.**
  `v4_delivery_contract_matrix_matches_the_documented_grace_and_calibration_bound`
  in `crates/core/src/lib.rs` pins the scorer-boundary contract for receipt
  delays `{0, 8, 16, 32, 33, 64, 92, 150}` ms across calibration
  `{-60, 0, +45}` ms. It mirrors `main.rs`'s watermark
  (`audible now - max(C, 0) - 32 ms`) and asserts acceptance exactly at
  `32 + max(C, 0) - C` ms, rejection above it, and that a delayed delivery
  never produces a second decision (one match or one miss, never both).

## Limitations

- No physical iPad, Web MIDI hardware or speaker route was available. The
  desktop record cannot reproduce or refute the device judder; the new trace
  columns are exactly what the outstanding physical-device session (see
  `PERFORMANCE.md`, issue 42 validation steps) should capture.
- Headless Chromium exposes no compositor presented-pixel telemetry; "presented
  displacement" here means the committed per-frame playhead position, not
  measured pixels.
- The desktop correlation never used the fallback in normal playback, so the
  residual's device-side distribution (WebKit updates
  `getOutputTimestamp()` on its own cadence) remains a device-session question.
