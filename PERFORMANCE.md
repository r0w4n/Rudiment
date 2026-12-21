# Rudiment performance engineering

Rudiment profiles its production WASM/Leptos, VexFlow, Tone.js and Web MIDI path in real Chrome. The harness is not a substitute scoring engine: fixtures enter through the same MIDI import callback, simulated device events enter through Web MIDI, keyboard events use the window listener, and feedback is observed in the rendered SVG.

## Runtime map

MIDI files are fetched/file-read in `web/js/bridge.js`, parsed and quantised by `crates/core`, stored in Leptos state, then engraved by VexFlow. During practice, Tone.Transport schedules metronome/reference audio independently of `requestAnimationFrame`. Web MIDI or keyboard events cross into the Leptos hit handler, the authoritative Rust scorer updates its provisional/confirmed projection, and the bridge paints the changed note or unmatched-strike marker in the input turn. The existing transport frame advances event time for confirmed misses and the slower UI tick updates counters and session state. Completion drains that same scorer and persists its summary to IndexedDB.

| Concern                                                                        | Implementation                                            |
| ------------------------------------------------------------------------------ | --------------------------------------------------------- |
| MIDI parsing, quantisation, tempo map, scoring                                 | `crates/core/src/lib.rs`                                  |
| App state, repetition, transitions, keyboard input, persistence calls          | `web/src/main.rs`                                         |
| Web MIDI, audio scheduling, notation, playhead, scrolling, feedback, IndexedDB | `web/js/bridge.js`                                        |
| Optional Highway presentation and SVG drawing                                  | `web/js/highway-controller.mjs`, `web/js/highway-svg.mjs` |
| Real-browser workloads and reports                                             | `scripts/performance`, `tests/performance`                |

## Commands and tiers

```bash
npm run perf:fast       # Tier A: 3 repetitions of small/medium plus interaction traffic
npm run perf:full       # Tier B: full matrix through 10,000 notes and dense simultaneous hits
npm run perf:endurance  # Tier C: 15-minute continuous loop, lifecycle and heap sampling
npm run perf:report     # render JSON results as Markdown
npm run perf:compare    # compare current fast results with the checked-in baseline
npm run perf:trace      # full suite with Playwright trace ZIPs
```

For an abbreviated endurance smoke test, run `node scripts/performance/run.mjs --tier endurance --duration-ms 30000 --output performance-results/endurance-smoke.json` after `npm run build`.

Tier A is suitable for pull requests. Tier B is on-demand and release-facing. Tier C is scheduled/on-demand and never requires MIDI hardware. Reports and traces are written below ignored `performance-results/`; baseline JSON and the before/after report are versioned.

## Workloads and observations

`scripts/generate-fixtures.mjs` deterministically creates 60, 120, 180 and 240 BPM SMFs: 64-note small, 480-note medium, 2,000-note large, 10,000-note extreme, and a dense 240 BPM exercise containing eighth-subdivision bursts and simultaneous kick/snare hits. The full suite combines those imports with rapid MIDI/keyboard traffic, feedback painting, playhead frames, scrolling, modal use, and pause/resume/restart transitions.

Interaction workloads also select bars 2, 3 and 5, start two repetitions and wait for the jump to bar 5. The recorded `noncontiguous.jumpResponseMs` is a diagnostic musical-duration observation, not a latency budget; it is captured after the existing gated measurements and does not change their baseline workload.

After those existing measurements the harness selects Highway and records the actual SVG renderer's per-update work separately as `highway.renderer_update_ms`. This diagnostic is not a notation or controller-only measurement and is not yet a gated baseline. The dense kick/snare fixture exercises the same multi-lane Highway used by imported kit exercises.

Directly observed values include callback work, import-to-render, notation rendering, score/feedback work, input-to-DOM-mutation latency, animation intervals, Long Tasks, response times, and Chromium precise heap size. Frame drops are estimated from intervals above 16.7 ms. `AudioContext.getOutputTimestamp()` helps align scheduled visual pulses, but the harness does not measure acoustic output, USB/driver latency, compositor-only work, or GC pauses unavailable through stable browser APIs.

## Findings and optimisations

The baseline identified notation layout as the dominant long task. The 10,000-note fixture repeatedly queried the complete SVG once for every one of 625 notation systems while calculating inter-system mark clearance. A single indexed DOM traversal removed that quadratic pass without changing engraving. Live input matching was already below the 2 ms p95 target and was not refactored.

Input processing was fast but note colour feedback waited for a 32 ms application-state tick. Feedback is now coalesced onto a frame-aligned fence and painted after that frame's rendering steps (see the frame-budget section below); UI counters remain throttled and Tone.Transport remains independent of rendering.

A Chrome regression test also exposed backward playhead jumps during hits: the feedback frame reused the slower UI progress value. Feedback now paints without repositioning the playhead, leaving position and scrolling to the transport-driven frame. The test observes SVG position mutations during repeated keyboard hits; it does not measure subjective smoothness or physical MIDI latency.

Further playhead investigation found that Tone's `Transport.ticks` uses the
clock's rounded tick at Tone's scheduling `now()` (100 ms ahead of the raw
audio context). The metronome sample is scheduled for its actual output time,
so that future position gave both playheads a systematic lead even with
otherwise smooth frames. Visual frames and pause/resume now query the _same_
Tone transport with fractional `getTicksAtTime()` at the estimated audio
output time (`getOutputTimestamp()` where available and valid, raw
`AudioContext.currentTime` otherwise). This is a position read, not a new
clock, extrapolator or audio scheduler. Frames delayed by scoring or browser
work render the current transport beat on the next opportunity.

## Main-thread frame budget and callback/task ordering (issue 35)

Measured production frame budget (fast tier, Chrome 158 on Linux x64, coincident
metronome beat, MIDI/keyboard hits, scrolling and pause/resume traffic):
transport-frame intervals p50 ≈ 16.7 ms with p95 ≈ 18.9 ms; the notation
playhead writes cost ≈ 0.1 ms p95 (`score_update_ms`) and the coalesced
feedback projection ≈ 2.1 ms p95 (`feedback_paint_work_ms`); end-to-end
input-to-painted-feedback p95 ≈ 17 ms. Tail distribution beyond the 60 Hz
vsync budget is recorded per run as `animation_frame_interval_ms` and
estimated dropped frames; these are desktop-Chromium observations only, not
physical-device (iPad) telemetry.

Ordering between rendering opportunities, as implemented and verified by the
focused regression test:

1. Web MIDI messages are captured synchronously in their own event turns and
   cross into the Rust scorer without waiting for a frame.
2. The single transport rAF callback writes the playhead, scrolling and
   metronome bookkeeping, then decides when scoring is due. All rAF callbacks
   of one rendering opportunity — including the transport frame — run
   ahead of that opportunity's style, layout and paint steps, so any work in
   that batch is on the same frame's critical path.
3. The scoring/UI tick runs as a zero-delay macrotask instead of inside the
   callback batch. A timeout is not a presentation fence: it typically lands
   after the dispatching frame's rendering steps but can be clamped or run
   directly before the next frame, so scoring still shares the inter-frame
   interval and can delay the next commit. Newest-tick coalescing keeps
   scoring state monotonic when ticks back up.
4. The feedback projection is applied in a macrotask scheduled from a
   frame-aligned rAF fence, so its SVG mutations and layout reads run after
   that opportunity's rendering steps rather than extending the callback
   batch the playhead commit depends on. Newest-projection coalescing means
   a projection arriving between fence and task replaces the pending one;
   nothing goes stale and no event is dropped. The mutation is presented on
   a following frame at the earliest; neither rAF nor timeout completion is
   presentation, and the compositor presents asynchronously.

This ordering is asserted by
`tests/e2e/performance-correctness.spec.ts` ("feedback SVG paint runs as a
task…"), which observes the event-loop turn of each `data-judgement`
mutation. The audit's iPad symptom remains attributed but unproven: no
physical-device frame measurements were taken, and desktop Chrome/WebKit
pacing cannot establish presented-frame smoothness on real kit.

An iPadOS field report (2022 iPad Air, 60 Hz) described both the notation
playhead and the opt-in wall-clock reference overlay lurching together, with
no MIDI hits and even at 30 BPM. Lock-step motion of both rAF loops rules out
the audio-clock bridge and feedback painting; it means frames themselves
stall. Auditing periodic work found exactly one main-thread activity during
otherwise steady practice: the practice-duration checkpoint wrote an
IndexedDB readwrite transaction every 5 seconds (`bridge.js`
`practiceTime`). That cadence is now 30 seconds; `stop()` on pause,
navigation, visibility change and pagehide still persists immediately and
`loadPracticeTime()` forces a checkpoint on read, so only a hard crash can
lose up to 30 seconds of a non-scored duration counter. A Playwright WebKit
probe (macOS, headless and headed, using the `?playhead-debug=1`
instrumentation) measured p50 17 ms frame intervals with no stalls over
32-second runs both before and after the change, so desktop WebKit does not
reproduce the report and the improvement must be confirmed on the device.
A low-cadence hidden-SVG playhead mirror was also tried and reverted: the
performance-correctness suite samples `#playhead` `data-beat` per frame as
the notation timeline readout (0.12-beat budget at 240 BPM), which a 100 ms
mirror cadence violates.

The optional Highway previously allocated/froze note and grid snapshots and
walked the whole visible SVG on every frame. It now retains guarded static
beat-window projections, updating only the moving SVG group between window
or feedback changes. Notation keeps its existing VexFlow engraving path,
caches the playhead element and viewport height, and avoids a synchronous
layout read during normal per-frame scrolling; metronome labels and beat LEDs
update only when their displayed beat changes. No full-score redraw was
needed for position or feedback. The performance harness continues measuring
the actual SVG renderer separately from notation.

On macOS/ARM Chrome 157 the fast medium-fixture interaction workload passed
its absolute gates. The final run measured 0.30 ms p95 for the actual highway
renderer (208 updates), 1.69 ms p95 for notation score updates (42 updates)
and 78.78 ms p95 for animation-frame intervals (34 samples). The initial
unmodified run measured 0.30 ms, 1.69 ms and 71.10 ms respectively; these
small, burst-heavy samples do **not** demonstrate a frame-rate improvement. The 250
synchronous synthetic MIDI hits still block the main thread and cannot be
painted during the stall. The full run measured highway renderer p95 of 0.30
ms (large), 0.20 ms (extreme) and 0.60 ms (dense), and 78.74 ms animation
interval p95 across its interaction workloads. A dense 2,560-hit/240 BPM
browser regression checks both views during frequent hits and a deliberate
90 ms stall; it verifies that the next frame recovers the current transport
position. A separate 30-second medium-fixture endurance run with repeated
64-hit batches and pause/resume cycles completed with the transport stopped
after cleanup; it is a lifecycle check, not a calibrated drift or memory
measurement. Neither headless Chrome nor simulated input measures device or
speaker latency, real-device display frame rates, or physical MIDI timing.

See `PERFORMANCE_REPORT.md` for the measured comparison. Large score import still causes an isolated main-thread task, especially at 10,000 notes. It occurs before practice, not recurrently during musical playback; renderer virtualisation should only be considered with further evidence and correctness coverage.

## Visual metronome interference investigation (issue 40, F16)

An iPad Air report describes jerky notation playhead movement that is reportedly
worse with the visual metronome and MIDI hits on; the highway view does not
appear to show the same symptom. The physical device and kit were **not**
available to the investigation, so no claim is made that the metronome is the
sole cause, or that the device symptom is resolved. The audit's limited desktop
callback samples (isolated >25 ms intervals with and without MIDI, the longest
interval occurring with visuals off) are consistent with ordinary scheduling
noise and do not establish a root cause.

Source reconciliation against current `main` confirmed the audit's
characterisation of `web/js/bridge.js`: pre-armed reusable WAAPI effects still
required, per beat or per frame, a `document.getElementById('visual-metronome')`
root query in `render` (every animation frame), `armNeedle` (every scheduled
even beat), `armPulse`, `pulse`, `armLights` and the teardown paths; a
`effect.getTiming()` read on every even beat before the needle's cheap
phase/duration early return; and an `effect.updateTiming({direction})` write on
every beat-light change even when the direction had not flipped. All of this
ran inside the same transport rAF callback batch as the notation playhead
commit. The needle re-anchor remains correctly gated (phase difference < 2 ms
with unchanged duration returns without touching the animation), so no
re-anchor change was made: the reconciliation found no evidence that reanchors
fire in steady state, and altering the 2 ms threshold would risk audible-phase
drift for no measured benefit.

Applied remediation is strictly bookkeeping removal on unchanged paths:

- the metronome root is cached with the same `isConnected` staleness policy as
  the beat dots, removing per-frame and per-beat root queries;
- the needle effect duration is cached from the last create/`updateTiming`
  write, so the steady-state even beat performs no effect-timing read (a stale
  value only skips the early return and falls through to the same
  `updateTiming` the uncached path ran);
- the light direction is tracked per dot, so `updateTiming` runs only when the
  direction actually flips; the audible-timeline `startTime` seek still runs
  every beat;
- opt-in `performanceProfile` metrics (`metronome_pulse_arm_ms`,
  `metronome_lights_arm_ms`) record the two arming channels independently, so
  a future device session can correlate scheduling/arming with
  `metronome_visual_jitter_ms`, the audible click and
  `animation_frame_interval_ms` without touching production behaviour.
  Issue 268 removed the pendulum sweep needle entirely, together with its
  `metronomeNeedle` bisection switch and the `metronome_needle_arm_ms`
  metric.

Residual uncertainty and required follow-up: the randomized all-off,
lights/labels-only, pulses-only and all-on comparisons with and
without MIDI and click state (F16 acceptance) still need a physical iPad
session; desktop observations cannot measure presented-frame smoothness.
Behavioral phase guarantees (subdivision, tempo changes, resize,
start/stop/restart) are covered by the existing `metronome-visuals` browser
suite; issue 268 removed the sweep needle and with it the resize-invalidation
regression test for the cached needle, not device smoothness.

## Steady-playback frame pacing and presentation metrics (issue 42)

The 2022 iPad Air notation-playhead jitter report could not be reproduced or
refuted from desktop observations; the existing gates measured callback and
mutation latency, not presented frames. Issue 42 adds measurement
infrastructure, deliberately split by latency kind:

- **Event-to-DOM-mutation** (`midi_event_to_mutation_ms`,
  `keyboard_event_to_mutation_ms`): MutationObserver resolution, which fires
  _before_ paint. The legacy `midi_event_to_paint_ms` /
  `keyboard_event_to_paint_ms` keys keep the historical mutation-or-250 ms
  timeout measurement so existing budgets stay comparable; each interaction
  scenario now also reports `mutationLatency.{midi,keyboard}` with the number
  of samples resolved by mutation versus by the 250 ms cap, so timeout-inflated
  samples can no longer masquerade as mutation latency.
- **Callback pacing** (`animation_frame_interval_ms`, and the steady-playback
  `pacing` channels below), always expressed relative to the _measured_
  refresh median (`refreshMs`), never a hardcoded 16.7 ms.
- **Missed-frame clusters**: intervals beyond 1.5× the measured refresh are
  counted as missed callback opportunities and grouped into consecutive
  clusters, so ordinary fractional 60 Hz jitter (roughly ±1 ms around the
  refresh) is not misclassified the way the old ">16.7 ms" estimate did.
  `estimated_dropped_frames` now uses the same refresh-relative threshold and
  records its `estimatedRefreshMs`.
- **Position/trajectory residuals**: steady-playback channels pair every
  animation-frame sample with the playhead position the presentation actually
  rendered (`#playhead[data-beat]`, recorded while performance counters are on)
  and the authoritative Tone.Transport position at the audio output time
  (`rudiment.currentAudioBeat()`). The per-frame change of
  `audioBeat − beat` removes the constant clock skew; a frozen playhead shows
  as a sustained residual drift (stall), a seek or late position update as a
  single large step (jump). See `scripts/performance/frame-metrics.mjs`, whose
  fault detection is unit-tested against injected missed frames, position
  discontinuities, repeated late updates and normal jitter
  (`tests/unit/frame-metrics.test.mjs`).

Steady channels run during undisturbed playback only (no scrolling, dialogs or
transitions): `notation_metronome` (the reported symptom configuration),
`notation_midi` (synthetic hits at 200 ms intervals), and `highway_midi` as the
comparison renderer. Each entry records the click state and instrumentation
state so the matrix is interpretable. Results appear per scenario (`steady`)
and summarised under `report.steadyPlayback` in the JSON output.

**What is deliberately not measured:** headless Chromium exposes no compositor
presented-pixel or GPU frame telemetry, so paint/presentation latency and
input-to-visible latency are reported as `unsupported` in every report rather
than estimated from callback regularity. Playwright tracing remains
interaction tracing, not a browser CPU/GPU trace. Callback regularity,
trajectory continuity and mutation latency are necessary diagnostics for the
iPad report, but none of them establishes presented-frame smoothness.

**Instrumentation overhead:** the fast tier runs one extra steady window per
instrumentation state (`instrumented` versus `uninstrumented` context, same
fixture and scenario) and reports `pacingP95DeltaMs` under
`report.instrumentationOverhead`. The uninstrumented context disables
`__RUDIMENT_PERF__`, all `performanceProfile` recording, the `data-beat`
writes and the harness frame sampler, so the comparison bounds callback pacing
only (positions are unobservable there by design).

**Physical iPad validation steps (still outstanding):** on the device, record
Chrome/WebKit or Safari version, iOS version, `devicePixelRatio`,
`hardwareConcurrency` and screen size (now emitted as per-scenario
`deviceIdentity` in every report), then use Safari Web Inspector or the
`?playhead-debug=1` overlay while a steady channel runs, capture a
Performance recording of steady playback with visual metronome and MIDI hits,
and compare missed-frame clusters and residual behaviour against the desktop
report. Desktop Chrome/WebKit QA — including any pass of this suite — does
not establish iPad presented-frame smoothness; the report's
`unsupported` block and `methodology.latencySemantics` state this so no
desktop result can be read as device validation. The traceability matrix of
the closed P1 remediations and the residual-gap analysis is in
[`docs/p1-playhead-judder-traceability.md`](docs/p1-playhead-judder-traceability.md).

`tests/performance/budgets.json` combines absolute interaction targets with a relative threshold, an absolute change floor, and minimum sample count. Relative comparisons are only enforced on matching OS/architecture. A single noisy sample is not authoritative. Chrome version, fixture manifest, commit, environment, sample counts and methodology are stored in every JSON report.

The comparator now also requires the same report schema, tier and scenario signature; missing required metrics, non-finite p95 values and inadequate candidate sample counts fail enforced runs. Relative gates additionally require a matching platform, architecture, CPU model and browser major version. Browser compatibility accepts structured `{ channel, version }` metadata and legacy Chrome user-agent strings, but reports a Playwright revision path with no Chrome version as unknown rather than guessing. `tests/unit/performance-compare.test.mjs` demonstrates that a deliberately regressed compatible sample fails, while an incompatible sample reports relative checks as diagnostic and still enforces the absolute budgets. The checked-in fast baseline was re-recorded by `npm run perf:fast:measure` on the Linux/x64 GitHub runner with structured `{ channel, version }` browser metadata and the runner CPU model, so matching hardware enforces the relative gate instead of always reporting it as diagnostic. A different CPU model or browser major is still reported as diagnostic, and repeat fast runs on one runner class vary for notation rendering, so relative failures should be read alongside the absolute budgets. Memory growth remains diagnostic because precise Chromium heap size is not controlled-GC leak evidence.

Headless input-to-paint results vary with animation-frame scheduling (16.5–31.9 ms p95 in the final repeated fast runs), so the 16.7 ms objective is reported but not used as a brittle absolute CI gate. Synchronous MIDI callback and score-update budgets remain absolute because they are substantially less scheduler-dependent.

## Isolated scoring feasibility

[`docs/scoring-frontier-study.md`](docs/scoring-frontier-study.md) records the opt-in native and Chrome/WASM frontier experiment, its separate scoring-policy proposal, reproduction commands and failed production gate. Its synthetic measurements are diagnostic only; the candidate is not integrated into the app and does not replace the real MIDI/audio performance harness or its budgets.

## Production scoring v4

[`docs/scoring-policy-v4.md`](docs/scoring-policy-v4.md) describes the bounded
local engine that replaced the separate live greedy and final global matchers.
The existing `midi_callback_ms` browser measurement includes Rust/WASM event
ingestion and provisional scoring; `score_update_ms` and
`feedback_paint_work_ms` cover the downstream Notation path, while
`highway.renderer_update_ms` remains the renderer-specific diagnostic. Miss
confirmation is advanced from the existing Tone frame with a 32 ms delivery
allowance and is checked in browser tests; no additional timer or animation
loop is measured. The fast, full and endurance commands remain the production
acceptance harnesses for callback tails, long tasks, heap use and audio
scheduling.

An opt-in native diagnostic exercises event ingestion, frontier advancement
and incremental feedback updates (confirmed deltas plus the current
provisional projection). One release-mode run on 2026-11-17 used macOS 25.6.0
arm64, Rust 1.99.1 and Node 22.23.1:

| Workload                       |             v4 p50/p95/p99/max ms | Final drain ms |
| ------------------------------ | --------------------------------: | -------------: |
| 500 notes, 250 ms              | 0.0042 / 0.0048 / 0.0097 / 0.0147 |         0.1369 |
| 500 notes, 62.5 ms             | 0.0119 / 0.0160 / 0.0251 / 0.0310 |         0.0638 |
| 2,000 notes, 62.5 ms, one gap  | 0.0153 / 0.0262 / 0.0286 / 0.1000 |         0.1273 |
| 10,000 notes, 62.5 ms, one gap | 0.0299 / 0.0399 / 0.0468 / 0.0655 |         0.3892 |

The historical private live-greedy measurements for the matching 500/250,
500/62.5, 2,000-gap and 10,000-gap workloads had p95 values of 0.0172,
0.0129, 0.0257 and 0.1370 ms respectively. These functions do different work:
the v4 diagnostic includes frontier confirmation and feedback deltas, uses an
exact raw note, and excludes Leptos signals, serialization, audio and browser
rendering. The comparison is therefore a native responsiveness check, not an
end-to-end latency claim. Reproduce with:

```sh
cargo run -p rudiment-core --locked --release --example scoring_v4
```

### Retained-state scaling (issue #348 F1)

`crates/core/examples/scoring_retained.rs` keeps the observed workload fixed
while the expected set grows to the continuous-loop chunk size. One
release-mode run on the same host and workload, before and after the
per-instrument indexing and observed-hit compaction:

| Expected / observed | Before p50 / p95 (ms) | After p50 / p95 (ms) |
| ------------------- | --------------------- | -------------------- |
| 480 / 2,000         | 0.0074 / 0.0092       | 0.0005 / 0.0014      |
| 3,840 / 2,000       | 0.0115 / 0.0183       | 0.0013 / 0.0015      |
| 115,200 / 2,000     | 0.1855 / 0.1984       | 0.0014 / 0.0016      |
| 115,200 / 20,000    | 0.1835 / 0.1924       | 0.0007 / 0.0010      |

The per-hit cost is now independent of the retained expected-set size. The
browser `score_update_ms` and `midi_callback_ms` measurements remain the
production budgets; this native diagnostic isolates the core work.

### Live timing-trend estimator (issue 532)

The signed timing-trend estimator (`crates/core/src/timing_trend.rs`) keeps
fixed scalar state only: an exponentially weighted mean error, a weighted
least-squares slope against musical position, and a weighted error spread. One
confirmed matched hit performs a constant number of arithmetic operations with
no allocation, `Vec` growth, sorting, string formatting, layout read or DOM
access, so its cost is independent of attempt length. The unit test
`update_is_bounded_constant_state_and_work` pins the constant footprint across
one million updates.

The estimator is now on the live practice path. Both scoring drains (the
transport frame and the MIDI hit turn) feed the same `TimingTrendHandle` from
`take_feedback_update`. That method returns each newly confirmed result exactly
once plus the current provisional projection (pinned by the core test
`v4_confirmed_updates_are_emitted_once_from_the_single_result_store`), and the
estimator itself ignores provisional, extra, wrong-instrument and missed
results. Results routed through the retained ledger of an outgoing attempt are
explicitly excluded, so a boundary tail never joins the successor's trend. The
trend resets at attempt start, tempo change, count-in, pause, resume and
selection change; web tests pin both the discard behaviour and that every
boundary is wired in production source. It remains coaching/presentation state
and changes no scoring, precision ownership or learning decision.

Isolate the native update cost with:

```sh
cargo run -p rudiment-core --locked --release --example timing_trend_study
```

The study prints ns/update at increasing history lengths; a flat series is the
constant-work evidence. The browser performance harness remains the authority
for end-to-end input-to-paint latency, frame intervals and Long Tasks on the
dense 240 BPM workload.

### Hysteretic Coach drift cue (issue 533)

The cue state machine (`crates/core/src/timing_cue.rs`) runs once per confirmed
matched hit over the estimator snapshot: a handful of scalar comparisons with
no allocation, no formatting and no DOM access. The overlay is pre-rendered
while Coach is on; only a cue transition changes its `data-cue` attribute, and
CSS animates opacity and transform alone. It is `pointer-events:none`, the
visual is `aria-hidden`, and a polite live region carries the plain wording.

The full-tier performance harness extends the dense 240 BPM interaction
scenario with a Coach off/on comparison (`coachCue` in the report): the same
restarted exercise and the same deliberately late hit pattern, recording
per-hit event-to-DOM-mutation latency (each hit awaited to its own mutation or
a 250 ms timeout), animation-frame intervals, Long Tasks, MIDI callback and
score-update work, cue transitions and the final cue for each pass. It is a
diagnostic comparison, like the Highway renderer measurement, not a new gated
baseline. Coach on must stay within run-to-run noise of Coach off; the raw
per-channel p95 values and their deltas are reported in the pull request. The
dense eight-onset-per-beat grid at 240 BPM bounds a blind hit's nearest-note
signed error to about half an onset (roughly 15 ms), so this workload can keep
the cue neutral; `cueTransitions` records whether it actually changed, and the
active-transition path is covered by the browser test.

#### Dense 240 BPM browser evidence

Two consecutive `full`-tier runs with the estimator enabled (Chrome 159,
Linux x64, AMD EPYC 9V74, 4 CPUs) on the dense 64-bar / 240 BPM / subdivision-8
highway workload, p95 of the raw samples:

| Observation              | Run 1   | Run 2   | Difference   |
| ------------------------ | ------- | ------- | ------------ |
| Input-to-paint (MIDI)    | 32.8 ms | 32.5 ms | 0.3 ms       |
| Animation-frame interval | 27.9 ms | 27.0 ms | 0.9 ms       |
| Long Task                | 1425 ms | 1446 ms | 21 ms (1.5%) |
| MIDI callback            | 1.00 ms | 0.80 ms | 0.20 ms      |
| Score update             | 0.30 ms | 0.30 ms | 0.00 ms      |
| Feedback paint work      | 4.60 ms | 4.80 ms | 0.20 ms      |

The two runs differ by well under a millisecond for input-to-paint and by about
one millisecond for frame intervals; the Long Task samples (two per run) are
dominated by exercise import/render setup at the start of the scenario, not by
per-hit work, and differ by 1.5%. These are run-to-run noise, and the per-hit
channels (score update, MIDI callback, feedback paint) are unchanged within
noise. No on/off baseline was available on this host: the checked-in full
baseline was recorded on darwin/arm64 and is not comparable, and the linux fast
baseline does not include the dense fixture. The fast suite
(`perf:fast:measure`) ran with the estimator live and passed every absolute
budget: `midi_event_to_paint` p95 39.70 ms, frame interval p95 17.96 ms, Long
Task p95 380.15 ms, MIDI callback p95 0.70 ms and score update p95 0.20 ms.
Its relative midi-to-paint comparison (+22.0% against the Chrome 158 / EPYC
7763 baseline) is diagnostic only because the browser major and CPU differ;
score update was unchanged at 0.20 ms.

## Hardware-in-the-loop

Simulation validates Rudiment's browser event path, filtering, matching and rendering, not physical latency. Use the USB drum-kit checklist in `TESTING.md` for actual devices. Record Chrome/OS, interface and drum module, connection type, audio route, calibration, at least 100 strikes at each tested tempo, and p50/p95/p99/max arrival-to-processing and acoustic/loopback measurements. Do not merge hardware results with simulated delivery latency.
