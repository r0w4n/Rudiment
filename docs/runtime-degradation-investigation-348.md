# Long-session timing degradation and runtime resource lifecycle (issue #348)

Investigation only. No production code, existing tests, scoring tolerances, dependencies or CI workflows were changed. Diagnostic instrumentation was injected by a harness at runtime and kept outside the production source tree.

- **Audited SHA:** `7b0a067dcc3997b02fa0d90a01bf54fd571e2aca` (`main`, 13 December 2026)
- **Environment:** Apple M4, 10 logical CPUs, 16 GiB RAM, macOS 26.6.2 (Darwin 25.6.0, arm64); Chrome 158.0.8127.109 (headless, 1440×900); Node 22.23.1; Rust 1.99.1; Trunk 0.22.1; Playwright 1.65.0.
- **Companion:** [#347](https://github.com/r0w4n/Rudiment/issues/347) owns clock correctness and the timing contract. This report owns degradation over time, resource lifecycle and retention.
- **Predecessors:** [PR #341](https://github.com/r0w4n/Rudiment/pull/341), [PR #366](https://github.com/r0w4n/Rudiment/pull/366), and the reports in `docs/timing-sensitive-browser-test-*.md`. Those reports were read in full and are treated as supporting evidence, not conclusions.
- **Delivery:** evidence, generator source and execution ledger are in `docs/runtime-degradation-investigation-348-evidence.md`; the executive answers are in `docs/runtime-degradation-investigation-348-summary.md`.

## 1. Question and answer status

| Question | Status | Section |
| --- | --- | --- |
| Does timing/responsiveness degrade over a long session? | **Not reproduced** in a 60-minute continuous run: frame p95 flat at 17 ms, zero post-startup long tasks, transport 120.0004–120.0006 BPM, hit lateness flat. | §4.2 |
| Is there a memory leak? | **No** for JS heap, DOM, listeners or audio nodes. WASM linear memory reaches a high-water mark and is never returned to the OS; the data is released on run change. | §4.2–4.4 |
| Does anything grow without an appropriate bound? | **Yes:** persistent session history (every observed hit) and the 240-loop expected-state expansion in ∞-loop practice. | §4.4, F2/F3 |
| Do lifecycle operations return to baseline? | **Yes** for DOM and listeners across 100 cycles; WASM high-water creeps +1.45 MB. | §4.3 |
| What is causal? | Confirmed: linear scans → growing per-hit cost; 240-loop expansion → 51/288 MB footprint; late delivery → fail-closed stop (age-independent); CPU contention → tail stalls. **Not** demonstrated: memory growth causing timing degradation. | §4.5–4.7, §6 |
| What remains unverified? | iPad/Safari, physical MIDI/audio/display latency, presented frames, real tab switches, cold-start root cause (#347). | §5, §8 |


## 2. Method

### 2.1 Workload

A production build was loaded and the deterministic `medium` performance fixture (30 bars, 120 BPM, subdivision 4, 480 onsets per loop) was played in **∞ LOOPS** mode with the metronome enabled and count-in zero. A harness-driven simulated Web MIDI kit dispatched one hit per notated sixteenth-note step, using the instrument the exercise asks for at that step. This yields a dense but musically valid workload (about 8 hits/s) that exercises transport, audio scheduling, WASM scoring, SVG feedback, DOM mutation and MIDI dispatch continuously.

### 2.2 Instrumentation and overhead

Instrumentation was injected with Playwright `addInitScript` only; no production file was edited. It records:

- passive animation-frame intervals (one lightweight callback per frame), Long Tasks, and a 100 ms event-loop-delay probe;
- `EventTarget` listener additions/removals by target and type (approximate; `once`/`AbortSignal` are not modelled);
- audio buffer-source and gain creation, and `ended` completion (wrapped through the `onended` property, not an added listener);
- WASM linear-memory size (via CDP `Runtime.queryObjects` on `WebAssembly.Memory.prototype`, cross-checked against an instantiation hook);
- retained JS heap (CDP `HeapProfiler.collectGarbage` followed by `Runtime.getHeapUsage`), Chrome `Performance.getMetrics` counters, and `Memory.getDOMCounters`;
- the application's own opt-in bounded counters (`__RUDIMENT_PERF__`), audio diagnostics, playhead HUD and playhead-debug trace;
- per-hit dispatch lateness within the notated step, MIDI receipt delay, and the app's `midi_callback_ms` work time.

Overhead is bounded and was measured rather than assumed: the harness adds one frame observer, one 100 ms timer, listener bookkeeping only on (un)registration, and checkpoint work once per 15 minutes. The application's own counters use preallocated/bounded rings (4096 samples per metric, 128-frame HUD ring). Checkpoint-only work (forced GC, CDP metrics, a 10 s clock regression and a 2 s reference-overlay sample) is excluded from the intervals it summarises: interval counters reset when read. The instrumentation's effect on frame pacing is reported in §4.1 by comparing the app's own `animation_frame_interval_ms` distribution against the harness observer's distribution; both are independent observers of the same frames.

### 2.3 Checkpoints

At 0, 15, 30, 45 and 60 minutes: retained heap after forced GC, DOM/listener counters, WASM memory, audio nodes, frame and event-loop distributions, long tasks, per-hit lateness, judgement counts, transport-vs-wall-clock regression, metronome schedule consistency, output-clock correlation residual, and UI/error state. Light telemetry (heap without forced GC, HUD percentiles, audio voice counts, error row) was recorded every minute between checkpoints.

## 3. Static resource lifecycle audit

Every persistent resource was traced to its creation site, owner, expected lifetime, cleanup mechanism and possible retention path.

### 3.1 JavaScript and browser resources (`web/js/bridge.js`)

| Resource | Creation / owner | Expected lifetime | Cleanup | Retention path assessed |
| --- | --- | --- | --- | --- |
| Page-lifetime document/window listeners (`visibilitychange`, `pagehide`, `click`, `resize`, pointer/keyboard capture) | Module scope, `bridge.js:114-163`, `344-355`; Rust root setup `main.rs:7823-8138` | Whole page | None by design | One registration per page; `Closure::forget()` at `main.rs:5222, 6468, 7830, 7858, 7896-7897, 8106, 8138` is intentional process lifetime, not per-exercise leakage |
| Web MIDI `midimessage` listeners | `bindMidiInputs`, `bridge.js:2552-2569` | Selected inputs | `input.removeListener('midimessage')` before every re-bind; WebMidi global lifecycle listeners guarded by `midiBound` (`2581`) | Re-binding does not duplicate |
| Score scroll listener | `renderScore`, `bridge.js:1919-1923` | Current score element | Removed when the container changes | Old SVG and its listeners are dropped together |
| Score keyboard/click listeners, drop listeners | `bridge.js:1767-1779`, `2598-2608` | Current SVG / drop target | SVG replacement; `AbortController` aborts previous drop handlers | No cross-render retention |
| Transport animation frame | `audio.start`, `bridge.js:1253-1368` | One active run | `audio.stop` cancels (`984`); generation guard rejects stale callbacks (`1254`) | At most one loop; superseded runs return |
| Deferred scoring tick | `deferTick`, `bridge.js:583-592` | One pending tick | Coalesced to the newest; timer cleared in `flushPendingTick` and on stop | Cannot accumulate |
| Playhead debug frame | `playheadDebug`, `bridge.js:1975-2072` | Diagnostic only | `pause()` cancels; bounded frame trace (4096, trims 1024) | Opt-in only |
| Visual metronome WAAPI animations | `bridge.js:363-568` | Per beat dot | Reused per dot; cancelled in `stop`/`freeze`/`clearLabels`; `pending` only fills under diagnostic switches and is drained by `render` | `pending` could grow only if pulse observation is enabled while rendering is disabled (diagnostic-only combination) |
| Audio context, master/limiter/gain graph | `audio.preload`, `bridge.js:724-737` | Whole page | Never closed (deliberate: one context for app lifetime) | One context; measured contexts = 1 |
| Per-hit buffer sources and gains | `playSnare`/`playDrum`/`click`, `bridge.js:865-975` | Until playback ends | `onended` disconnects and removes from `voices`, `scheduledVoices`, `openHatVoices`; `stop` stops scheduled voices (`990-995`) | Active-source count measured over the soak |
| Transport scheduled events (`scheduleOnce`, `scheduleRepeat`) | `audio.start`, `bridge.js:1097-1219` | One run | `transport.cancel(0)` and `clickRepeatId` cleared in `stop` (`989`) | Tone owns the event list for the run |
| Metronome/reference schedule logs | `bridge.js:1106-1126`, `1194` | Diagnostic ring | Shifted at 64 / 512 entries | Bounded |
| Decoded sample buffers | `audio.preload`, `bridge.js:738-810` | Whole page | Never released (cache) | Fixed after load |
| Performance profile samples | `performanceProfile`, `bridge.js:224-233` | Diagnostic only | Cap 4096 per metric, oldest quarter dropped | Bounded |
| IndexedDB session history | `saveSession`, `bridge.js:2626`; loaded in `main.rs:7589-7604` | Persistent user data | Only user "Clear history" (`practiceTime.clearHistory`, `bridge.js:112`) | **Unbounded by design**: every completed run appends a record containing all observed hits |

### 3.2 Rust/WASM resources (`web/src/main.rs`, `crates/core/src/lib.rs`)

| Resource | Creation / owner | Expected lifetime | Cleanup | Retention path assessed |
| --- | --- | --- | --- | --- |
| Reactive signals/effects/memos | Component setup (`main.rs:4239-5192`) | Component (page) lifetime | Leptos owner scope | One root component; effects are not recreated per exercise |
| Presentation host binding | `bind_presentation_snapshot`, `main.rs:5066-5084` | Page lifetime | `on_cleanup(unbind_presentation)` | Highway mount/unmount disposes controller (`bridge.js:278-282`) |
| Run callback slots (`frame`, `done`, `handoff`, `launch`, `advance`, `drain`, `pending_launch`) | `main.rs:5360-5368`, `4272-4291` | One run / handoff | Replaced on each launch; `reset_run`/`stop_for_navigation` clear them (`6364-6427`) | Old closures are dropped, not stacked |
| `observed` / `accepted_observed` hit vectors | `main.rs:4328`, `6988` | One run | Cleared on start/stop/restart/loop boundary (`5854, 5921, 5969, 5987, 6129, 6201, 6373, 6410, 6601, 7082, 8074`) | Reset per run |
| `repeat_attempt_summaries` | `main.rs:4333`, `5955` | Repeat-practice run | Cleared at run start/stop (`6380, 6418, 6608, 7088`) | Grows per failed/accepted attempt within one repeat run |
| `history` session records | `main.rs:4354`; loaded `7590-7602`; appended `5304` | Page + persistent | User clear only | Grows with completed runs and their stored hit lists |
| `IncrementalScorer` (`crates/core/src/lib.rs:996-1013`) | One per run | One run | Dropped with the run | `observed`, `invalid_results`, `confirmed_log` retain every hit for the run; expected hits are expanded per continuous-loop chunk (`CONTINUOUS_LOOP_CHUNK = 240`, `main.rs:515`) |
| Live presentation projection | `main.rs:3057-3170` | Current run | Replaced per loop/attempt; unmatched markers capped at 256 (`LIVE_UNMATCHED_FEEDBACK_LIMIT`, `549`) | Bounded visual projection |
| Diagnostics ring | `main.rs:3834`, `2075-2086` | Page | Fixed `DIAGNOSTICS_RING_LEN = 12` | Bounded |
| Calibration timers | `main.rs:819-868` | One calibration attempt | `clear_calibration_timers` before retry/cancel (`4892, 4928`) | Cleared |
| Thread-local save/precision handles | `main.rs:82-88`, set `5180-5184` | Page | Replaced at setup | One per page |

### 3.3 Cross-language ownership

- Rust owns the scoring frontier and the canonical hit log; JavaScript owns audio scheduling and the presentation projection. The frontier is advanced from Rust (`advance_event_time`, `main.rs:5558`) using the transport frame's callback time, while MIDI events are delivered through WebMidi into the Rust callback (`7429`). The 32 ms delivery grace (`SCORING_DELIVERY_GRACE_MS`, `547`) is the ordering contract between them; §6 revisits it.
- Callbacks passed Rust→JS are retained in explicit slots until replaced (`CallbackSlot`), which keeps WASM closures alive exactly as long as the run needs them. No `Closure::forget` is used for per-run callbacks.
- The presentation snapshot closure is retained by a `StoredValue` for the page and unbound on cleanup.

### 3.4 Intentional bounded caching versus unbounded growth

**Bounded (verified in source):** performance profile (4096/metric), playhead-debug trace (4096, trims 1024), metronome and reference schedule logs (64/512), diagnostics ring (12), live unmatched markers (256), audio voice sets (entries removed on `ended`), score feedback maps (rebuilt per update), WASM memory (grows in pages only if allocation requires it).

**Unbounded but product data:** IndexedDB session history and the in-memory `history` vector, including a copy of every observed hit per session. Growth is one record per completed run; no pruning or retention policy exists.

**Run-scoped accumulation:** the Rust scorer's `observed`, `invalid_results` and `confirmed_log`, plus the app's `observed` vector, grow with hits until the run ends. In continuous ∞-loop mode a run spans up to `CONTINUOUS_LOOP_CHUNK = 240` loops (about four hours at 120 BPM for the medium fixture), so this is bounded per run but not by a small constant. Whether it returns to baseline after the run is measured in §4.4.

## 4. Measurements

### 4.1 Baseline, instrumentation overhead and the 0-minute checkpoint

The 0-minute checkpoint is taken about 12 s after playback starts, so it still contains cold-start effects: frame p95 67 ms, event-loop max 101 ms, three long tasks (up to 154 ms) from WASM/audio/notation initialisation, and a cold output-clock residual of −11.1 ms. It is reported for completeness but is **not** the steady-state baseline. The 15-minute checkpoint is the first comparable steady-state point.

Instrumentation overhead is bounded by construction (one frame callback, one 100 ms timer, registration-only listener bookkeeping) and is checked by comparing two independent observers of the same frames: the harness observer measured p95 17 ms, and the application's own `animation_frame_interval_ms` measured p95 18.4–18.5 ms across the soak. Both describe one refresh interval; the fraction of a millisecond difference is histogram bucketing, not added load. Checkpoint-only work is excluded from the intervals it summarises.

### 4.2 60-minute continuous soak

Workload: `medium` fixture, ∞ LOOPS, metronome on, one simulated MIDI hit per notated sixteenth (≈8/s), 7,194–7,203 hits per 15-minute interval. Full records are in the evidence appendix.

| Checkpoint | Retained JS heap (MB) | JS backing storage (MB) | WASM linear memory (MB) | DOM nodes | CDP event listeners | Frame p95 / max (ms) | Event-loop p95 / max (ms) | Long tasks (n / max ms) | Hit dispatch late mean / max (ms) | Transport-fitted BPM | Click-offset span (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- | --- | --- | ---: | ---: |
| 0 min | 10.95 | 4.17 | 53.61 | 9,460 | 393 | 67 / 195.6 | 101 / 101.4 | 3 / 154 | — | 120.0005 | 0.00 |
| 15 min | 11.97 | 4.17 | 55.51 | 9,463 | 473 | 17 / 66.7 | 4 / 21.9 | 0 / 0 | 8.62 / 65.7 | 120.0005 | 0.24 |
| 30 min | 12.22 | 4.17 | 58.13 | 9,465 | 482 | 17 / 66.6 | 4 / 12.3 | 0 / 0 | 8.66 / 59.6 | 120.0005 | 0.29 |
| 45 min | 12.07 | 4.17 | 62.13 | 9,467 | 477 | 17 / 100.0 | 3 / 16.4 | 0 / 0 | 8.37 / 18.5 | 120.0004 | 0.25 |
| 60 min | 12.06 | 4.17 | 62.13 | 9,461 | 479 | 17 / 66.7 | 4 / 47.6 | 0 / 0 | 8.37 / 25.6 | 120.0006 | 0.26 |

Observations:

- **JS heap plateaus.** After forced GC the retained heap is 11.97–12.22 MB from minute 15 onward, with no upward trend; the least-squares slope over all five points (15.5 kB/min) is entirely the warm-up step from 10.95 to 11.97 MB. The un-forced telemetry oscillates between 16 and 38 MB in a sawtooth; that is exactly the signal that must not be mistaken for a leak.
- **DOM and listeners are flat.** Node count varies by 7 elements (9,460→9,467→9,461) and CDP event listeners by up to 89 (393 at 0 min, 482 at 30 min, 479 at 60 min). The listener delta between 0 and 60 minutes is entirely `AudioBufferSourceNode:ended` handler properties on live audio nodes (net 2→62); every application listener category (`window`, `document`, SVG, buttons, MIDI, IndexedDB) has equal additions and removals. No listener accumulation was found.
- **WASM linear memory grows once and plateaus.** It rises 53.61→62.13 MB between 0 and 45 minutes (+8.5 MB), then is unchanged at 60 minutes. This is the scorer's run-scoped retained state (`observed`, `confirmed_log`, filled `expected_results`) plus the application's `observed` hit vector, which are deliberately kept until the run ends; it is consistent with ~28,800 retained hits at the end. WASM memory never shrinks, so this is a high-water mark, not evidence of a per-loop leak. Release after a run change is measured in §4.4.
- **Frame pacing does not degrade.** Steady-state frame p95 is 17 ms at every checkpoint; maxima (66–100 ms) are isolated events with no trend, and long-task count is zero after startup. Event-loop p95 stays 3–4 ms.
- **Timing accuracy does not degrade.** Dispatching one hit per sixteenth, mean lateness within the step is 8.37–8.66 ms at every checkpoint (the remainder is frame quantisation at dispatch), and 99.97% of feedback writes are `perfect` (14,388–14,404 perfect out of 14,400 per 15 minutes; each hit writes two judgement attributes, so this is two writes per hit). A handful of `good`/`late` entries occur, with no increasing trend.
- **No cumulative clock drift.** A 10 s regression of the audible transport against `performance.now()` gives 120.0004–120.0006 BPM against a nominal 120 at every checkpoint, and the offset of the scheduled metronome clicks (`performanceTime − beat × 500 ms`, 64 clicks per sample) spans only 0.24–0.29 ms within a checkpoint and 0.26 ms across checkpoints. The constant component is a scheduling origin, not drift.
- **Reference-overlay position error is not a production metric.** `playheadDebug` compares the production playhead with an opt-in reference overlay that integrates its own tempo model from a stored origin. Its p95 error grew to 7.6 beats by 45 minutes and reset to 1.5 at 60 minutes, while the production metronome offset, transport BPM and frame pacing stayed flat. This is a limitation of the diagnostic overlay's independent integration, not evidence of production playhead drift; it is recorded so it is not misread.
- **Signed hit error (15-minute repeat with the later instrumentation):** n = 7,209, mean **+5.48 ms**, SD **5.30 ms**, max 68 ms. The positive bias is expected from rAF-quantised dispatch - a hit is stamped after its step boundary, never before - and the spread is one frame's worth of jitter. WASM memory at 15 minutes in this repeat was 55.51 MB, identical to the 60-minute run's 15-minute checkpoint.

### 4.3 Lifecycle churn

Ten minutes of repeated exercise loading (small/medium alternating), start, pause, resume, restart, stop, view toggles, settings/statistics dialogs, simulated background/foreground and MIDI disconnect/reconnect: **100 cycles, 0 failures**. Every checkpoint was normalised by stopping the run and re-loading the same fixture before measuring.

| Cycle | Retained heap (MB) | DOM nodes | CDP event listeners | WASM memory (MB) |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 7.73 | 4,346 | 332 | 2.29 |
| 10 | 8.67 | 4,346 | 404 | 3.28 |
| 20 | 8.54 | 4,346 | 332 | 3.34 |
| 30 | 8.69 | 4,346 | 420 | 3.41 |
| 40 | 8.63 | 4,346 | 332 | 3.47 |
| 50 | 8.79 | 4,346 | 404 | 3.47 |
| 60 | 8.75 | 4,346 | 332 | 3.60 |
| 70 | 8.85 | 4,346 | 404 | 3.60 |
| 80 | 8.87 | 4,346 | 332 | 3.67 |
| 90 | 8.98 | 4,346 | 401 | 3.67 |

- **DOM is exactly constant** across 100 load/unload cycles (4,346 nodes at every normalised checkpoint), and live listener counts alternate only with whether a run is active (332 idle, 401–420 active), always returning to the same base. Exercise loading/unloading leaves no DOM or listener residue. The registration wrapper's raw addition counts for re-rendered SVG elements (e.g. `SVGRectElement:keydown` +3,496) do grow, because each re-render adds handlers to elements that are then discarded; the CDP live-listener count - which is what governs memory - does not grow.
- **JS heap grows 0.31 MB over 80 cycles after the initial warm-up** (about 4 kB/cycle). This is small and could be allocator fragmentation or slow retention; 100 cycles cannot distinguish those. No unbounded per-cycle object graph was found in the source audit.
- **WASM high-water creeps +1.45 MB over 100 cycles** (about 14.5 kB/cycle) and never decreases. WASM memory cannot be returned to the OS, so this is a high-water effect; it is consistent with allocator fragmentation around per-run allocations rather than a retained data leak.
- Background/foreground: 5/5 simulated freeze→active transitions resumed with the audible beat advancing (e.g. 1.581→1.985). MIDI disconnect/reconnect: 4/4 transitions restored the input. Long tasks during churn are UI transitions (5 per 10 cycles, max 156 ms); frame p95 stays 17 ms.

### 4.4 Fixed cost and release: 1 loop versus the 240-loop continuous chunk

Measured on fresh pages, 3 s after start, with WASM memory read from the live `WebAssembly.Memory` instances and JS heap sampled after forced GC.

| Fixture | Mode | WASM before (MB) | WASM during run (MB) | Start latency (ms) | WASM after exercise change (MB) | JS heap after change (MB) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| medium (480 onsets/loop) | 1 loop | 2.42 | 2.49 | 260 | 2.56 | 10.51 |
| medium | ∞ (240-loop chunk) | 2.42 | **53.61** | 279 | **53.61** | 7.53 |
| dense (2,560 onsets/loop) | 1 loop | 3.67 | 4.65 | 331 | 4.65 | 10.66 |
| dense | ∞ (240-loop chunk) | 3.67 | **293.08** | 358 | **293.08** | 7.74 |

This confirms the fixed-cost mechanism: `CONTINUOUS_LOOP_CHUNK = 240` (`main.rs:515`) expands every expected hit for 240 loops (`expanded_sequence_hits`, `main.rs:2706-2735`, called at `6596-6600`), and the scorer clones them (`IncrementalScorer::new`, `crates/core/src/lib.rs:1015-1059`) and allocates a result slot per expected note. The cost is linear in notated notes per loop and is paid at start in ∞-loop practice: about 51 MB for the medium fixture and 288 MB for the dense fixture. Start latency itself is only ~20–30 ms worse, so this is a memory-footprint issue, not a start-time issue.

Changing the exercise releases the Rust-side data and the JS heap drops (10.6→7.5 MB and 23.1→7.7 MB), but **WASM linear memory remains at its high-water mark**. This is not a leak (the pages are reusable) but the tab never returns the memory to the OS for its lifetime.

### 4.5 Controlled contention

CPU availability was reduced two ways: Chrome DevTools CPU throttling (4× and 6×), and four concurrent pages each running the same workload. Worker count is not used as a load measure. All runs are five-minute fresh sessions; the 60-minute unloaded soak is the age control. Interval figures are steady state (the 0-minute startup sample is excluded).

| Condition | Hits / 5 min | Hit lateness mean / max (ms) | Judgements (Δ) | Frame p95 / max (ms) | Event-loop p95 / max (ms) |
| --- | ---: | --- | --- | --- | --- |
| Unloaded (60-min soak, 15-min windows) | 7,194–7,203 | 8.37–8.66 / 18.5–65.7 | ~14,400 perfect per window, ≤4 other | 17 / 66.7–100.0 | 3–4 / 12.3–47.6 |
| 4× CPU throttle | 2,399 | 8.52 / 109.7 | 7,186 perfect, 9 good, 9 missed | 17 / 433.4 | 5 / 453.9 |
| 6× CPU throttle | 2,398 | 8.74 / 104.1 | 7,188 perfect, 9 good, 15 missed, 3 late | 17 / 666.6 | 8 / 619.3 |
| 4 concurrent pages | 2,367 | 7.98 / 48.8 | 6,723 perfect, 378 good, 3 missed | 17 / 216.6 | 2 / 109.5 |

- Reduced CPU availability does not change steady-state p95 frame pacing (17 ms in every condition) but enlarges the tail (max 217–667 ms versus 67–100 ms unloaded) and the hit-error tail, converting Perfect hits into Good, Late or Missed. Startup is the most affected phase: at 6× throttle the 0-minute frame p95 was 150 ms with an 800 ms maximum, after which the app recovered.
- Four concurrent pages produced far more Good judgements than CPU throttling, despite a lower mean lateness: the pages compete as real processes while each keeps dispatching, so a larger fraction of hits cross the 20 ms Perfect window.
- These are fresh-session effects of available CPU, not age effects. Under every condition the transport-fitted BPM stayed 120.0006–120.0009, the metronome offset span ≤0.31 ms, and the preserved-timestamp probe was rejected exactly as in the unloaded fresh and aged pages.
- Distinguishing late hits from late delivery: the workload stamps each hit at dispatch, so the Good/Late/Missed shifts above are genuinely late strikes. The preserved-timestamp probe is the opposite case (accurate timestamp, late delivery) and was rejected in all conditions. Under contention the app does not silently re-time either.

### 4.6 Native scorer scaling

The production `IncrementalScorer` was exercised natively (release, Rust 1.99.1) with synthetic expected sets of 480, 3,840 and 115,200 notes at 125 ms spacing, feeding one hit per expected note and recording `advance_event_time + observe + take_feedback_update` per iteration. This isolates the matching/frontier work from browser, audio and rendering.

| Expected notes | Observed hits | Early p50 (ms) | Late p50 (ms) | p95 (ms) | Max (ms) |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 480 | 2,000 | 0.0040 | 0.0043 | 0.0043 | 0.0257 |
| 480 | 20,000 | 0.0029 | 0.0318 | 0.0351 | 2.3123 |
| 3,840 | 2,000 | 0.0154 | 0.0119 | 0.0170 | 0.0225 |
| 3,840 | 20,000 | 0.0141 | 0.0422 | 0.0431 | 0.1973 |
| 115,200 | 2,000 | 0.4150 | 0.4357 | 0.4672 | 0.6879 |
| 115,200 | 20,000 | 0.4470 | 0.3797 | 0.6377 | 8.8607 |

Two independent scalings are visible: cost grows with the expected-note count (p50 4.0 µs → 415 µs for 240× more expected notes) and with the retained observed count at small expected counts (late p50 4.3 → 31.8 µs for ten times more observed hits). `local_candidates` scans the entire expected and observed vectors (`crates/core/src/lib.rs:1277-1331`), and `finalize_invalid_hits`/`provisional_feedback` scan all observed hits per tick/update (`1406-1443`, `1445-1519`). The maximum 8.86 ms is a frontier jump settling many notes at once. These are native numbers; the browser adds WASM, signal and serialisation cost, which the soak's `score_update_ms` and `midi_callback_ms` measure.



### 4.7 Preserved-timestamp delivery at age

At the end of the soak, a MIDI event stamped 150 ms in the past was delivered to the aged page. It was rejected: “Scoring stopped to preserve reliable results: MIDI event at 3613344.500 ms arrived behind the confirmed scoring frontier at 3613447.400 ms”. A fresh page reproduced the same rejection (“event at 2997.800 ms … frontier at 3093.500 ms”). The behaviour is therefore a fixed property of the frontier/delivery ordering contract, not a function of session age; it is [#347](https://github.com/r0w4n/Rudiment/issues/347)'s delivery contract to resolve. It also shows that the 60-minute run ended cleanly rather than degrading into it.

## 5. Browser and hardware considerations

### 5.1 Executed

Desktop Chrome 158.0.8127.109 on macOS 26.6.2 / Apple M4, headless, 1440×900, with simulated Web MIDI and the browser's default (headless) audio output. This establishes software timing, resource lifecycle and long-session behaviour on one desktop configuration only.

### 5.2 Available but not executed

Native Safari 26.6.2 is installed, and `safaridriver` exists, but Safari remote automation is disabled by default and enabling it requires local administrative authorisation and the Develop menu; no Safari session was run. Playwright's WebKit engine is not Safari and was not substituted. The iPad/Safari and physical-kit paths were unavailable. None of these were validated.

### 5.3 Real-device procedure (iPad + electronic kit), not executed

1. **Setup.** On iPad: Settings → Safari → Advanced → Web Inspector on. Connect to a Mac, open Safari → Develop → the iPad page. Install the app from the preview/Pages URL, connect the drum module through a USB-C adapter or hub, and note iPad model, iPadOS, Safari version, module, connection type, audio route, sample rate, buffer size and latency calibration in the session log.
2. **Baseline.** Reload the page, open Settings → diagnostics, enable performance counters and (optionally) the playhead reference overlay. Record `window.rudiment.audioDiagnostics()` and the HUD (`rAF p95/p99/max`, tick p95/max) at rest.
3. **Long session.** Practice a dense exercise in ∞ LOOPS with the metronome for 60 minutes. At 0/15/30/45/60 minutes capture: Web Inspector Memory timeline (Safari does not expose `performance.memory`), `document.getElementsByTagName('*').length`, `audioDiagnostics()` (active/scheduled voices, transport beats, click schedule), HUD frame percentiles and any error row. Safari's Web Inspector has no `getEventListeners()` equivalent; use the Elements → Event Listeners panel for sampled nodes and note the limitation.
4. **Physical MIDI.** Play steady quarter notes at 60 and 120 BPM against the metronome; open the MIDI diagnostics drawer and record `Δreceipt` per message, any `⚠ stamp-domain` warnings, burst runs and the wrapper version. This is the measurement WebKit's timestamp domain needs.
5. **Audible timing.** Record the iPad speaker/headphone output with a microphone or loopback interface, and the stick strikes acoustically or through the module's direct out. Compare click onsets and strike onsets over the hour (waveform cross-correlation). Do not use screen-recording audio alone to claim acoustic latency.
6. **Visual sync.** Record the screen and audio together (high-speed camera or a screen recording with an audio track) and compare the playhead crossing each notehead with the click and the strike.
7. **Lifecycle.** Lock/unlock, switch apps, change audio route (speaker/headphones/BT), reconnect MIDI, and repeat a checkpoint after 30 minutes of use to observe thermal or low-power throttling.

Report device-model-specific results only; desktop emulation cannot substitute for any of these steps.

## 6. Findings and recommendations

Severity is impact-oriented (P0 critical, P1 high, P2 medium, P3 low). Confidence separates source certainty from runtime/device certainty. All findings are investigation outputs; no fix is applied.

### F1 — Progressive per-hit scorer cost from linear scans over retained state (P2, high confidence)

- **Source:** `crates/core/src/lib.rs` `local_candidates` (`1277-1331`) iterates the entire `expected` and `observed` vectors for every settled note; `finalize_expected` (`1333-1404`) calls it once per expected note; `finalize_invalid_hits` (`1406-1443`) iterates all observed hits on every frontier advance and scans all expected hits for each expired one; `provisional_feedback` (`1445-1519`) iterates all observed hits and calls `local_candidates` per instrument on every feedback update, allocating `vec![false; observed.len()]`. `observe_with_arrival` appends to `observed` (`1133-1142`) and nothing prunes it. `CONTINUOUS_LOOP_CHUNK = 240` (`web/src/main.rs:515`) makes the expected set large in continuous practice.
- **Reproduction:** `node tests/e2e/_diag348/soak.mjs --mode soak --minutes 60 …`; `cargo run -p rudiment-core --locked --release --example _diag348_scale`.
- **Measurements:** browser `score_update_ms` p95 0.1 → 0.4 → 0.4 → 0.5 → 0.5 ms and max 0.1 → 1.1 ms at 0/15/30/45/60 min; `midi_callback_ms` max 2.3 → 3.8 ms. Native per-hit p50 4.0 µs at 480 expected notes versus 415–447 µs at 115,200 (240× the state, about 100× the time), p95 0.64 ms and max 8.86 ms at 115,200 expected / 20,000 observed.
- **Root cause (confirmed):** per-note and per-tick work is linear in the total expected and observed counts, and those counts are never compacted. Cost therefore grows with session length and with the continuous-loop chunk.
- **Impact:** low today on this desktop (browser p95 ≤0.5 ms against a 16.7 ms frame), but it is paid on every hit and tick, scales with exercise density, and affects iPad-class CPUs more. The native worst case (8.9 ms) is a meaningful fraction of a frame. It is a confirmed degradation mechanism, not yet a confirmed user-visible defect.
- **Remediation:** keep per-instrument ordered structures of unconfirmed expected and unconsumed observed hits with advancing cursors; compact consumed observed hits into counters; reuse a scratch bitset; answer the wrong-instrument question from the same indexed structure. This removes the dependence on total session length.
- **Expected benefit:** per-hit cost becomes O(log n + local window) instead of O(E + n); the observed 0.5 ms browser p95 and 8.9 ms native max should fall toward the low-E values.
- **Regression:** native scaling benchmark with an absolute budget and a ratio budget (E=115,200 versus E=480); a 3-minute browser soak asserting `score_update_ms` p95 < 2 ms and no growth after warm-up.
- **Dependencies:** none on #347; it is a core-internal optimisation that must preserve scoring results exactly.

### F2 — ∞-loop practice pre-expands 240 loops of expected state (P1, high confidence for allocation, medium for device impact)

- **Source:** `CONTINUOUS_LOOP_CHUNK = 240` (`web/src/main.rs:515`), loop count mapping (`5414-5419`, `6591-6600`), `expanded_sequence_hits` (`2706-2735`, clones every hit and formats a new `id` string per loop), and `IncrementalScorer::new` (`crates/core/src/lib.rs:1015-1059`), which clones all expected hits and allocates `expected_results = vec![None; expected.len()]`.
- **Reproduction:** `node tests/e2e/_diag348/soak.mjs --mode alloc …` and `--mode alloc --fixture dense …`.
- **Measurements:** medium fixture, 3 s after start: WASM 2.42 → 2.49 MB with 1 loop versus 2.42 → **53.61 MB** with ∞ loops; dense fixture: 3.67 → 4.65 MB versus **293.08 MB**. Start latency only +19 ms and +27 ms. After changing the exercise the Rust data is released (JS heap 10.6→7.5 MB and 23.1→7.7 MB), but WASM memory stays at the high-water mark. The 60-minute soak shows the high-water rising from 53.61 to 62.13 MB as run state accumulates, then plateauing.
- **Root cause (confirmed):** 240 loops of expected hits are eagerly materialised, duplicated into the scorer, and given a result slot each, with one heap string per looped hit. This is a fixed cost proportional to notes × 240, independent of elapsed time.
- **Impact:** every ∞-loop practice session reserves roughly 51 MB for a 480-onset exercise and ~288 MB for a 2,560-onset exercise, permanently in the tab's WASM high-water. On desktop this is affordable; on iPad Safari's tighter per-tab limits it is a plausible tab-reload/termination risk for dense imported exercises (not verified on device). Most sessions need far fewer than 240 loops of look-ahead.
- **Remediation, two tracks:** (a) semantics-preserving reductions: share expected hits with the scorer instead of cloning, replace formatted per-loop `String` ids with a compact `(source id, loop)` key, and avoid `Vec<Option<HitResult>>` for the whole chunk (results settle in order); (b) reduce or lazily extend the chunk, which changes loop-handoff semantics and must be sequenced after #347 establishes the clock/ordering contract.
- **Expected benefit:** track (a) should cut the footprint several-fold without behaviour change; track (b) makes it proportional to actual practice length.
- **Regression:** a WASM-memory budget in the alloc scenario (medium and dense), scoring-equivalence tests across loop boundaries, and the existing loop/handoff browser suites.
- **Dependencies:** track (b) depends on #347; track (a) is independent.

### F3 — Unbounded persistent session history duplicates every observed hit (P2, high confidence)

- **Source:** `SessionRecord` includes `observed: Vec<ObservedHit>` (`web/src/main.rs:1757-1776`), written on every completed run (`5276`, `5304`) through `saveSession` (`web/js/bridge.js:2626`) into the `sessions` object store with no retention limit; all records are loaded into memory at startup (`web/src/main.rs:7589-7604`). Only an explicit user clear removes them (`bridge.js:112`).
- **Reproduction:** `node tests/e2e/_diag348/soak.mjs --mode history …`.
- **Measurements:** three completed short runs with 64 observed hits each produced 100,817 bytes of JSON: 33,605 bytes/run and ~525 bytes per observed hit. A 60-minute continuous run with about 28,800 hits extrapolates to ~15 MB for one record (estimate from the measured per-hit size, not a saved 60-minute record). All of it is re-read at startup.
- **Root cause (confirmed):** history is append-only product data with no cap, and each record duplicates per-hit data already summarised in `SessionSummary`.
- **Impact:** storage and startup memory grow without bound over months of use; on iPad this competes with the WASM footprint in F2. It is not a runtime leak - it is intentional persistence with no retention policy.
- **Remediation:** add a retention policy (recent N plus aggregates), stop storing the full observed list (or store a bounded sample), and load history lazily/paginated. Preserve export.
- **Expected benefit:** bounded startup memory and storage while keeping statistics and recent sessions.
- **Regression:** unit tests for retention/pruning, a browser test that an oversized history is pruned, and a startup-time measurement with synthetic history.
- **Dependencies:** none on #347.

### F4 — Repeat-practice attempt summaries accumulate for a whole run (P3, high confidence)

- **Source:** `repeat_attempt_summaries` (`web/src/main.rs:4333`) receives a full clone of every attempt summary (`5955`) and is cleared only at run start/stop (`6380`, `6418`, `6608`, `7088`).
- **Reproduction:** run repeat-bar practice for many attempts and read `runtime` heap growth; source-level count. Not separately measured in this investigation.
- **Measurements:** source-only; per attempt the summary includes all hit results, so a long repeat session retains hundreds of summaries.
- **Root cause (confirmed):** the final combined summary is computed from all attempt summaries at the end, so they are all retained.
- **Impact:** low; several MB in an hour-long repeat session.
- **Remediation:** fold attempts into a running aggregate (the combination is already a pure function) or retain only what the final UI needs.
- **Expected benefit:** constant memory per repeat session.
- **Regression:** equivalence test of combined summaries, memory test for long repeat runs.
- **Dependencies:** none.

### 6.1 Explicitly cleared within test limits

- No JS-heap leak: retained heap plateaus at ~12 MB over 60 minutes and returns to the same base across 100 churn cycles; DOM nodes are exactly constant under churn and audio-node counts stay bounded (≈30 active voices).
- No listener leak: every application listener category has matching additions/removals; only harness-owned audio `onended` handlers vary with live nodes.
- No frame-pacing degradation: p95 17 ms at every checkpoint and quarter; long tasks zero after startup.
- No transport drift: 120.0004–120.0006 BPM over an hour and a metronome offset span of 0.24–0.29 ms.
- No hit-accuracy degradation: 99.97% Perfect feedback writes with flat mean lateness.
- Delivery-frontier rejection is age-independent (fresh and 60-minute pages behave identically); this is #347's contract, not a degradation.
- The cold-start clock-origin discrepancy reported by #366 is a startup effect, not cumulative drift: the hourly drift statistic is a difference between checkpoints and is insensitive to a constant startup offset.

## 7. Proposed stability criteria and regression tests

Measured budgets for the reference workload (medium fixture, ∞ loops, metronome, one hit per sixteenth, 60 minutes):

- Retained JS heap after forced GC: ≤ warm baseline + 20%, ≤ +2 MB, and post-warm-up slope ≤ 0.05 MB/min.
- WASM memory: no growth after minute 30 in a soak; ≤ +2 MB per 100 churn cycles.
- DOM nodes ±2%; application listener categories ±5; active audio buffer sources ≤ 64.
- Frames: p95 ≤ 20 ms, p99 ≤ 34 ms, max gap ≤ 250 ms; event-loop p99 ≤ 20 ms; long tasks after startup ≤ 1 per 15 min.
- Timing: fitted transport BPM within ±0.01% of nominal; metronome offset span ≤ 1 ms per window and ≤ 1 ms between checkpoints; hit lateness mean ≤ 12 ms with no upward trend; zero frontier-interruption errors for on-time events.
- Delivery: on-time events accepted; an accurately stamped event delivered 150 ms late is rejected with the documented error (never silently accepted or silently re-timed).
- Scorer scaling: native p95 at 115,200 expected / 20,000 observed within 4× of the 480-note case and below 1 ms.

Proposed automated coverage:

1. Extend the existing `perf:endurance` tier with these checkpoint invariants and a machine-readable verdict (nightly; a 60-minute variant on demand). The current endurance tier already samples heap and lifecycle every second for 15 minutes.
2. A short churn Playwright test (20 cycles) asserting node/listener counts return to baseline and no error row appears.
3. A core scaling unit test using synthetic 115,200 expected / 20,000 observed hits with an operation or time budget, to catch reintroducing O(E²) scans.
4. Keep the existing bounded-ring and unmatched-marker cap tests; add a test that the preservation frontier rejects a preserved-timestamp event delivered after the watermark (already present in core).

## 8. Limitations

- One desktop Chrome configuration on Apple M4, headless; no native Safari, iPad, physical MIDI, acoustic audio or presented-pixel measurement. Headless audio has no physical output path.
- No compositor or GPU telemetry; frame intervals are callback pacing, not presented frames.
- Heap figures are retained heap after forced GC through CDP, not V8 GC pause traces (not exposed to page content); allocator fragmentation is inferred, not traced.
- The 60-minute soak is a single run; the 15-minute repeat and the 5-minute contention runs are independent but shorter. Rare long-session events cannot be excluded from a single run.
- The reference-overlay position error is a diagnostic artifact and is not used as a production timing claim.
- The history extrapolation (~15 MB per 60-minute record) is derived from the measured per-hit JSON size, not from a saved 60-minute record.
- The iPad memory risk in F2 is a platform-limit inference; no device was available.
- Chrome was used headless, so background/foreground was simulated through the page lifecycle API rather than a real tab switch.

## 9. Reproduction

The complete runnable generator, exact commands, environment and raw records are in the [evidence appendix](runtime-degradation-investigation-348-evidence.md). The temporary diagnostic harness is not committed; its full source is reproduced there, and the production build is verified by the repository's own fingerprint mechanism.
