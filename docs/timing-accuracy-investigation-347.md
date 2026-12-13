# Timing accuracy, master clock and synchronisation (issue 347)

Status: **investigation only.** No production code, scoring threshold, dependency
or workflow was changed. This report establishes a source-backed timing map at
the audited revision, independently checks the two P1 findings carried from
[PR #366](https://github.com/r0w4n/Rudiment/pull/366), and proposes a measurable
specification and regression plan for independent validation before remediation.

- **Audited revision:** `eb570767ce56cd3fff2426cbafa7c12f5bf23523` (issue #347
  implementation snapshot, 13 December 2026). All line references are to this
  revision.
- **Environment of this audit:** Linux x64 central CI runner. Source audit,
  static derivation and one focused Rust check only. No browser, audio device,
  MIDI hardware or iPad was available here, so **no new physical or browser
  measurement is claimed.** Retained measurements from #366 are cited as prior
  evidence, not re-executed.
- **Focused check run:** `cargo test -p rudiment-core --locked late_delivery`
  (3 late-delivery tests, all passed). See the
  [evidence appendix](timing-accuracy-investigation-347-evidence.md).
- **Companion:** #348 owns time-dependent degradation and resource lifecycle;
  this report owns timing correctness and architecture. The two share the
  metric definitions in §9.

## 1. Verdict

The architecture has one authoritative musical clock (Tone.Transport, rendered
by the Web Audio thread) and a coherent event-time scoring engine. Those are
real strengths. The audit confirms two timing-contract weaknesses at this
revision, both previously observed by #366:

1. **Cold-start origin pinning.** The scoring origin is computed once from
   `perfAt(...)` while `getOutputTimestamp()` may still be unusable. Later
   playback and the playhead use the now-usable correlation, but the scoring
   origin is never reconciled with it. #366 measured a 58.6–61.4 ms internal
   discrepancy on four cold starts versus at most 0.03 ms when warm. The source
   path confirms the mechanism; the magnitude was not re-measured here.
2. **Event-time versus delivery-time.** An accurately timestamped MIDI event is
   rejected if it reaches the scorer more than the 32 ms delivery grace behind
   the transport-derived watermark, even when its target note is still open.
   The app then stops scoring to preserve confirmed results. This is fail-closed
   integrity behaviour, but it is also a responsiveness limit. #366 observed a
   stop after 150.4–151.7 ms of delivery delay; the existing core tests
   reproduce the same contract deterministically.

Neither finding is evidence of a wrong musical threshold or of a physical
latency number. Calibration, output latency and the display path still require
real-device measurement.

## 2. Clock and timebase map

Every timing value in the app belongs to one of these domains. There is no
wall-clock clock in the musical path.

| # | Clock / domain | Produced by | Unit and epoch | Used for | Code at audited SHA |
|---|---|---|---|---|---|
| C1 | AudioContext rendering clock (`currentTime`) | Web Audio | seconds, context origin | Audio scheduling, fallback output time | `web/js/bridge.js:849` |
| C2 | Output timestamp pair (`getOutputTimestamp()`) | Web Audio | `{contextTime: s, performanceTime: ms}` correlated estimate | Preferred output-time projection | `web/js/bridge.js:847-855` |
| C3 | `performance.now()` | Browser | ms, performance time origin | rAF comparison, MIDI receipt diagnostic, missing-stamp fallback, calibration, visual arming | `web/js/bridge.js:1259`, `2559`; `web/src/main.rs:7415-7419` |
| C4 | `MIDIMessageEvent.timeStamp` (forwarded by WebMidi.js 3.3.1) | Browser Web MIDI | ms, nominally the performance time origin (DOMHighResTimeStamp) | Authoritative hit event time in scoring | `web/js/bridge.js:2552-2566`; `web/src/main.rs:7414-7427` |
| C5 | Tone.Transport ticks / PPQ / seconds | Tone.js 15.1.22 | musical beats, audio-time scheduled | Musical clock, clicks, note onsets, playhead | `web/js/bridge.js:238-244`, `1009-1228` |
| C6 | Animation-frame timestamp | `requestAnimationFrame` | ms, performance origin | Presented playhead projection | `web/js/bridge.js:1253-1275` |
| C7 | Rust session timeline | `rudiment-core` f64 ms | ms, `origin_ms + elapsed_ms_at_beat(...)` | Expected-note targets, watermark, judgements | `crates/core/src/lib.rs:1029`, `1144-1166` |
| C8 | Persisted settings / results | localStorage / IndexedDB | wall-clock only for storage metadata | Survives reloads | `web/src/main.rs:5156-5158`, `7736-7740` |

Conversions:

- Correlated output time: `output = contextTime + (now - performanceTime) / 1000`
  (`web/js/bridge.js:852`).
- Fallback output time: `currentTime - outputLatency` (`web/js/bridge.js:849`).
- Inverse projection: `perfAt(audioTime) = now + (audioTime - outputTime(now)) * 1000`
  (`web/js/bridge.js:861-864`).
- Musical beat at output time:
  `transport.getTicksAtTime(outputTime(now)) / transport.PPQ`
  (`web/js/bridge.js:238-244`).

The Web Audio specification describes `getOutputTimestamp()` as a correlated
estimate, not a guarantee of physical output latency
([Web Audio §getOutputTimestamp](https://www.w3.org/TR/webaudio/#dom-audiocontext-getoutputtimestamp)).
The Web MIDI specification defines the event timestamp at system receipt, not
at handler execution ([Web MIDI §MIDIInput](https://www.w3.org/TR/webmidi/#midiinput)).
Those two facts are the basis of the delivery-time finding in §6.2.

## 3. End-to-end pathways

### 3.1 Metronome and audio scheduling

`audio.start` (`web/js/bridge.js:1009`) establishes `transportStart` before
scheduling content (`:1071-1078`):

- immediate starts: `max(currentTime + updateInterval, outputTime(now) + lookAhead)`;
- otherwise `Tone.now()`.

Tone 15.1.22 defaults to a 100 ms look-ahead and a 50 ms scheduler update
interval; the bridge reads `clock.lookAhead` and `clock.updateInterval` directly
(`:1074`). Clicks are scheduled on the audio timeline and their performance time
is projected for the visual metronome (`:1118-1130`). The first practice grid
step is deliberately scheduled directly on the Web Audio timeline so a busy main
thread cannot make the repeat skip it (`:1174-1218`); the repeat then continues
(`:1219`). The audio rendering thread keeps the audible grid while JavaScript
scheduling callbacks may be late. This is the correct separation.

### 3.2 Scoring origin and the expected-note timeline

For a fresh run, `runPerformance = perfAt(transportStart + countInSeconds)`
(`web/js/bridge.js:1076`) is passed to Rust through `onFrame`
(`:1246`). Rust derives the session origin at
`session_start = start - elapsed_ms_at_beat(offset, bpm, tempo_map)`
(`web/src/main.rs:5653-5654`, `2799-2806`). The incremental scorer builds every
expected target as `origin_ms + elapsed_ms_at_beat(beat, bpm, tempo_map)`
(`crates/core/src/lib.rs:1029`). The origin is then pinned for the run: later
frames recompute `session_start` from the same `start` and the current tempo map,
not from the current output correlation.

### 3.3 MIDI input to scoring

The WebMidi.js listener forwards the browser's `event.timestamp` unchanged and
records `receiptMs = performance.now()` separately
(`web/js/bridge.js:2552-2566`). Rust calls `midi_hit` with the wrapper timestamp,
falling back to `performance.now()` only when it is absent
(`web/src/main.rs:7414-7427`). `hit_input` subtracts the saved calibration
(`:6920`) and submits the event to the retained or active scorer
(`:6978-6983`). On each transport frame the watermark advances:

```
watermark = min(session_start + elapsed_ms_at_beat(beat), now)
            - max(latency_ms, 0) - 32 ms
```

(`web/src/main.rs:5727-5732`; the constant is `:547`). The core rejects an event
whose calibrated time is strictly behind the watermark
(`crates/core/src/lib.rs:1127-1132`). The app turns that error into a visible
stop rather than rewriting confirmed results (`web/src/main.rs:5791-5799`).

### 3.4 Visual playhead and beat indicators

The transport frame (`web/js/bridge.js:1253-1367`) reads the same Transport at
two sampling bases:

- scoring, completion, `lastBeat` and the visual metronome use callback time
  `now = performance.now()` (`:1259`, `:1273`, `:1291`, `:1321`);
- the presented playhead projects the same transport at the rAF timestamp when
  the callback is at most 10 ms late, otherwise at callback time
  (`:214`, `:1274-1275`).

A backward jitter clamp of 0.05 beats is applied only to the presented
projection (`:1288`), never to the scoring beat. The scoring/UI tick is
dispatched as a separate macrotask (`:1338`, `deferTick` at `:584-592`) so it
does not extend the playhead commit's callback batch. Completion is checked
against callback-time `elapsedBeats` (`:1350`), not against the projected beat.

### 3.5 Calibration

The audio-led calibration schedules 4 count-in clicks and 12 woodblock cues at
80 BPM on the audio clock, projecting cue times with `perfAt`
(`web/js/bridge.js:1382-1403`). Rust matches a snare note-on to the nearest open
cue within ±300 ms (`web/src/main.rs:560-567`, `706-719`), records
`error_ms = timestamp_ms - cue.time` (`:725`), rejects outliers with median +
scaled MAD and returns the median retained error (`:750-792`). A positive offset
therefore means the device/player was **late**; it is applied by subtracting it
from hit timestamps (`:6920`). That sign convention is internally consistent.
The offset is persisted in settings and MIDI profiles (`:7403`, `7736-7740`).

## 4. Timing architecture diagram

```
                       ┌──────────────────────────────┐
  Web Audio thread ───►│ AudioContext rendering clock │──► speakers
                       │ currentTime / getOutputTimestamp()
                       └──────────────┬───────────────┘
                                      │ correlation (or fallback)
                                      ▼
  Tone.Transport ◄───────────── outputTime(now) ─────────────┐
       │                                                      │
       │ ticks/PPQ                                            │
       ├──► click scheduling (look-ahead 100 ms) ──► audible metronome
       │                                                      │
       ├──► elapsedTransportBeats(run, t)                     │
       │        ├── t = callback now  ──► scoring watermark   │
       │        │                        completion, lastBeat │
       │        └── t = rAF timestamp ──► presented playhead ──► notation/highway
       │                                                      │
       └──► runPerformance = perfAt(transportStart + countIn)│
                    │                                         │
                    ▼                                         │
  Rust origin = start - elapsed(offset)                        │
       │                                                      │
       ├── expected target = origin + elapsed(beat)            │
       ├── watermark = min(origin + elapsed(beat), now) - latency - 32 ms
       │                                                      │
  MIDI event timestamp ──► calibrated = timestamp - latency ──┘
       │                         │
       │                         ▼
       │                 IncrementalScorer.observe
       │                 reject if calibrated < watermark
       ▼
  receiptMs (diagnostic only)

  rAF timestamp ──► presented playhead ──► notation / highway / beat dots
```

## 5. Software-observable latency and error budget

These are separate quantities and must not be added into a single "latency"
number. Retained values are from the cited prior records, not new runs.

| Quantity | Observable in software? | Retained value / bound | Source |
|---|---|---|---|
| Metronome scheduling horizon | Yes (scheduled audio time vs context time) | 100 ms look-ahead, 50 ms update interval | Tone 15.1.22 defaults used at `bridge.js:1074` |
| First-click origin vs later native projection, cold | Yes (internal) | +58.976, +61.366, +59.657, +58.569 ms | #366 table, retained |
| Same, warm | Yes (internal) | -0.030, -0.026, -0.021, +0.019 ms | #366 table, retained |
| Correlation vs context fallback residual | Yes (internal estimate) | p50 4.13 ms, p95 8.51 ms, max ≈8.5 ms | #75 desktop record, `docs/playhead-clock-projection.md` |
| rAF callback delay (desktop) | Yes | p50 0.70 ms, p95 1.00 ms, max ≈1 ms | #75 desktop record |
| Presented vs callback-sampled playhead | Yes (position) | 0.26 px p50, 0.38 px p95, <0.5 px max | #75 desktop record |
| MIDI wrapper timestamp → receipt | Yes (diagnostic `receiptMs`) | Distribution not retained; foreign-domain/burst audit exists | `bridge.js:2559`, `docs/midi-timestamp-audit.md` |
| Event delivery delay that can trigger a stop | Yes (derived, see §6.2) | >32 ms after event time if a tick runs first | `main.rs:547`, `5727-5732`; `lib.rs:1127` |
| Observed delivery delay that did stop scoring | Yes (diagnostic) | 150.4–151.7 ms in 3/3 | #366, retained |
| Perfect / Good / match windows | Configuration | 20 / 60 / 100 ms (match may narrow to ≥35 ms) | `lib.rs:840-842`, `1789-1811` |
| Note decision frontier | Derived | target + 200 ms | `lib.rs:1154` |
| Scoring delivery grace | Configuration | 32 ms | `main.rs:547` |
| Presented jitter clamp | Configuration | 0.05 beat = 50 ms at 60 BPM, 25 ms at 120, 16.7 ms at 180 | `bridge.js:223`, `1288` |
| Pad → MIDI device → OS → browser | **No** (external) | Unverified | Needs hardware |
| Audio output device latency | Only estimated | Unverified physically | `getOutputTimestamp` is an estimate |
| Speaker → air → ear | **No** | Unverified | Needs acoustic measurement |
| Display compositor → photons | **No** | Unverified | Needs camera |
| Human motor variability | **No** | Player-dependent | Statistical measurement |

What software can observe is the *internal consistency* of these estimates. It
cannot prove physical accuracy. A synthetic MIDI event with a controlled
timestamp is not a physical strike, and an AudioContext correlation is not a
measured speaker onset.

## 6. Independent validation of the two P1 findings

### 6.1 P1: cold-start origin and correlation

**Retained evidence (#366).** Four minimal cold-start samples compared the
stored first-click performance time with a later native output-clock projection
of the *same* audio target: +58.976, +61.366, +59.657 and +58.569 ms. Four warmed
samples differed by at most 0.03 ms. At cold first source start the native pair
was `{contextTime: 0, performanceTime: 0}` with output latency zero; later the
pair was usable with 24 ms output latency.

**Source mechanism (independently traced here).**

1. `outputTime` prefers the correlated pair only when
   `performanceTime > 0`, `contextTime` is finite and non-negative, and the pair
   is within 1 s of `now`; otherwise it returns
   `currentTime - (outputLatency || 0)` (`web/js/bridge.js:847-859`).
2. `runPerformance` is computed once with `perfAt` (`:861-864`, `:1076`) and is
   passed to Rust (`:1246`). Rust pins it as the session origin
   (`web/src/main.rs:5653-5654`).
3. Later frames still call `elapsedTransportBeats`, which uses the **current**
   `outputTime` (`web/js/bridge.js:238-244`), and the playhead uses that path
   (`:1273-1275`). Scoring targets, by contrast, use the pinned origin
   (`crates/core/src/lib.rs:1029`).

**Root cause (source-supported inference).** Pinning the origin from the
fallback before the output pair is usable leaves a constant origin offset
relative to later correlated playback. It is not corrected on subsequent
frames, so it lasts for the whole run unless a pause/resume rebases the origin
(`web/src/main.rs:5655-5662`) or a new run is started.

**Direction and impact.** The stored first click is *earlier* than the later
projection by the measured amount. Expected targets are therefore earlier than
the audible grid by roughly the same amount, biasing an on-time physical hit
toward **Late** (error = hit − target ≈ +60 ms) near the 60 ms Good boundary.
The playhead can remain visually correct because it uses the current
correlation; that is precisely why this is an internal inconsistency rather
than a display bug.

**Does calibration mask it?** Not established. Calibration cue times are also
projected with `perfAt` at scheduling time (`web/js/bridge.js:1399`). If the
correlation is still unusable then, cue times carry the same bias and
calibration would absorb it into the saved offset; if it has become usable,
calibration would measure the real device offset and leave the run-origin bias
in scoring. A paired cold/warm calibration-vs-origin experiment is required.
Applying a universal 60 ms correction or a startup sleep is **not** justified.

**Classification:** confirmed internal inconsistency (source); measured
magnitude retained from #366 (not re-measured here); physical audible impact
unverified.

### 6.2 P1: event time versus delivery time

**Contract derivation.** Let `E` be the event timestamp (performance ms),
`T = min(origin + elapsed(beat), now)` the musical-now term,
`L = max(latency, 0)`, and `G = 32 ms`. The
watermark is `W = T - L - G`
(`web/src/main.rs:5727-5732`). The event is submitted as `E - L`
(`:6920`) and rejected when `E - L + 1e-6 < W`
(`crates/core/src/lib.rs:1127-1132`). Substituting `T`:

```
E - L < T - L - G   ⇔   T - E > G   (calibration L cancels)
```

So the 32 ms grace is independent of calibration: an event is rejected when its
delivery is more than 32 ms behind the transport at the moment the tick runs.
The note's own match window does not enter this test; the event can be on time
for its note and still be behind the watermark. Whether a tick runs before or
after the input callback decides the race.

**Deterministic reproduction (ran here).**
`cargo test -p rudiment-core --locked late_delivery` passed 3 tests, including
`v4_retained_ledger_rejects_late_delivery_behind_its_watermark`, which advances
the watermark to 3751.0 ms and observes a 3750.9 ms event: the result is
`LateDelivery`, the note stays a single decision and finishes as missed
(`crates/core/src/lib.rs:4658-4689`). This is software-contract evidence, not a
physical measurement.

**Retained browser evidence (#366).** In three diagnostics, an event stamped at
its scheduled target but delivered 150.4–151.7 ms later made the real app show
`Scoring stopped to preserve reliable results` (3/3). Nominal grace is 32 ms, so
the observation is consistent with the derivation above.

**Genuine late strike versus delayed delivery.** From the timestamp alone they
are indistinguishable. `receiptMs` exists only in diagnostics
(`web/js/bridge.js:2559`) and is not part of the scoring decision. Preserving
the event timestamp is correct (a late strike must stay late); the open question
is how to handle an on-time event whose *delivery* was delayed. The current
answer is fail-closed: stop rather than reopen settled notes
(`web/src/main.rs:5791-5799`). That protects data integrity but costs the rest
of the practice attempt. No change to the grace, frontier or timestamp
semantics is proposed here.

**Classification:** confirmed production behaviour and responsiveness limit
(source + retained browser evidence + deterministic core test). Real-device
incidence is unverified.

### 6.3 Playhead correctness under contention

The playhead is a *presentation* projection of the transport; it is not scoring
ground truth. Three correctness properties are separable from frame pacing:

- **Monotonicity inside a run:** the presented beat is clamped against
  `run.presentedBeat` for jitter-sized backward steps only (`bridge.js:1288`).
  A genuine seek or loop restart is larger and passes through. Across a
  repeat-bar attempt the run is replaced, so a reset is intentional; across a
  continuous loop the scorer continues and the presenter is reset at the loop
  index change (`web/src/main.rs:5712-5725`).
- **Settling and timeouts:** completion and note settlement use callback-time
  beats (`bridge.js:1350`; `main.rs:5727-5736`), so a slow presented frame does
  not create a second musical clock. A delayed frame advances the watermark
  across several notes, but the core settles each at its own frontier
  (`lib.rs:1153-1162`).
- **Frame pacing:** measured separately. #366's historical CI log shows the
  49.9 ms p95 failure running with **two** workers, and local runs at one, two
  and four workers passed on a different M4 host. A two-worker cap is therefore
  not proof of reliability. No new pacing measurement was made here.

## 7. Lifecycle audit

| Transition | What the code does | Timing consequence / risk |
|---|---|---|
| Count-in | `countBeats` converts to `countInSeconds`; origin is set at `transportStart + countInSeconds` (`bridge.js:1059`, `1076`) | First downbeat may be struck up to one match window early and still score (`main.rs:2783-2785`, `6945-6968`). Guard is scorer-active, not origin-sign. |
| Start | Transport starts at an explicit audio time; origin pinned (`bridge.js:1071-1078`, `1226-1228`) | Cold-start correlation may be unusable (§6.1). |
| Stop | `flushPendingTick`, stop transport at current audio time, cancel, clear observers (`bridge.js:979-996`) | Avoids scoring state loss and look-ahead bleed. |
| Pause | Settles pending tick, preserves origin in `paused_run_start_ms`, freezes displayed position (`main.rs:6251-6316`) | A straggler frame is ignored while paused (`:5529-5531`). |
| Resume | `session_start` recomputed; observed hits and scorer rebased (`main.rs:5655-5662`; `lib.rs:1196-1219`) | Preserves relative timing across the pause, but also re-pins the origin to the new correlation. |
| Restart / reset | Clears scorer, drain, presentation and origin (`main.rs:6368-6396`) | Clean state. |
| Seek / bar selection | New run at an offset; origin can legitimately be negative (`main.rs:2774-2776`, `2799-2806`) | Negative origin is handled deliberately. |
| Loops / bar repeats | Continuous loops keep one scorer across iterations; repeat-bar attempts create a new attempt and rebase accepted hits to the canonical origin (`main.rs:5920-5997`) | Boundary routing uses expected identity and event time (`:6909-6941`). |
| Tempo change | `retime_tempo_map` at the current beat; `scorer.retime` moves unconfirmed targets; `set_audio_tempo` (`main.rs:6471-6507`; `lib.rs:1168-1194`) | `run_start_ms` is recomputed from the new map while the scorer origin stays; feedback origin can diverge (plausible risk, not measured). Pre-start adjustment in `bridge.js:1005` uses `performance.now()` directly, a mixed-clock path. |
| Subdivision | Affects click grid and visual arming only (`bridge.js:1059`, `1118-1130`, `1219`) | Should not change scoring; verify. |
| Adaptive handoff | Successor adopts the running transport; `runPerformance` is the boundary's exact performance time; previous ledger drains (`bridge.js:1020-1056`; `main.rs:5999-6018`; `lib.rs:1079-1087`) | Preserves one clock and completed decisions; the boundary hit is routed by attribution. |
| Background / foreground | rAF stops while audio continues; a late frame anchors at callback time (`bridge.js:1274`) | Recovery is one frame by construction; pending callbacks and scoring backlog need measurement. |

## 8. Calibration audit

- **What it measures:** the player's snare strikes against audio-scheduled cue
  times projected into performance time. It is an input+output *constant*
  offset estimate, not a clock correction.
- **Sign convention:** `error = hit - cue`; positive means late; the saved
  offset is subtracted from every hit (`main.rs:725`, `6920`). Consistent, and
  confirmed by unit tests that expect `+45` for late and `-60` for early
  (`main.rs:917-920`).
- **Robustness:** 10 measured beats, ±300 ms windows, median + scaled-MAD
  outlier rejection, quality gate for consistency (`main.rs:560-567`,
  `750-792`).
- **What it cannot correct:** variable jitter, clock drift, cold-start origin
  changes, display latency, or a wrong MIDI timestamp domain. It also cannot
  distinguish an on-time strike delivered late from a late strike.
- **Persistence risk:** the offset is stored per settings and per MIDI profile
  (`main.rs:7403`, `7736-7740`) but is not tied to an audio route or device
  identity. A headphone/interface change can silently invalidate it.
- **Unverified:** whether calibration absorbs the §6.1 cold-start origin error;
  whether the physical sign matches the software sign on real hardware.

## 9. Findings

Classification: **confirmed** = source plus deterministic test or retained
measurement of the stated mechanism; **plausible risk** = source-supported but
not measured; **unverified** = requires hardware or a new experiment. Severity
is about user impact if the condition occurs, not its measured incidence.

| ID | Finding | Class | Severity | Evidence | Reproduction | Impact | Confidence | Root cause | Proposed remediation / verification |
|---|---|---|---|---|---|---|---|---|---|
| F1 | Cold-start scoring origin pinned from fallback and never reconciled with later output correlation | Confirmed mechanism; magnitude retained | High | `bridge.js:847-864`, `1076`, `1246`; `main.rs:5653-5654`; `lib.rs:1029`; #366 cold/warm table | Repeat the minimal pass-through clock diagnostic described in #366 (its generator is not retained in the committed appendix) | Up to ~60 ms scoring bias in affected starts; playhead can stay correct | High source; medium user impact | One-shot origin pinning before C2 is usable | Re-anchor origin when C2 becomes usable, with explicit run/iteration policy and provenance diagnostics; test cold/warm/count-in/tempo/seek. No fixed offset. |
| F2 | On-time event delivered >32 ms late is rejected and the attempt stops | Confirmed | High (robustness) / medium incidence | `main.rs:547`, `5727-5732`, `5791-5799`; `lib.rs:1127-1132`; #366 150 ms observation; focused test passed | Delay an accurately stamped event behind a tick; existing core test at watermark 3751 vs event 3750.9 | Practice aborts; confirmed results preserved | High mechanism; low incidence | Delivery backlog outruns the 32 ms watermark grace | Measure receipt-delay distribution; define a non-fatal late-input policy that never reopens settled notes; keep fail-closed integrity tests. |
| F3 | Post-start tempo change can make the feedback/`run_start_ms` origin diverge from the scorer origin; pre-start tempo uses a mixed clock | Plausible risk | Medium | `main.rs:6471-6507`, `5653-5662`; `bridge.js:1005`; `lib.rs:1168-1194` | Change tempo mid-run, compare `run_start_ms` with `scorer.origin_ms` and feedback position | Wrong feedback marker/iteration or first-hit guard; judgement may still be correct | Medium | Derived origin recomputed from new tempo map while scorer origin is fixed | Add a focused test asserting origin consistency across tempo changes; rebase explicitly if required. |
| F4 | Calibration can be stale across device/route changes and may absorb or miss origin error | Plausible risk | Medium | `main.rs:6920`, `7403`, `7736-7740`, `750-792` | Change audio route/MIDI device after calibration; compare suggested offset | Residual systematic timing error | Medium | Offset persisted without route/device identity | Tie calibration to device/route identity, prompt re-calibration on change, and test with a known-late simulator. |
| F5 | Playhead and scoring intentionally sample different bases (rAF timestamp vs callback now) | Confirmed design | Low | `bridge.js:1273-1275`, `1321-1339` | Source trace | None if scoring never consumes the presented beat | High | Presentation vs assessment separation | Keep; add a test that no scoring path reads `presentedBeat`. |
| F6 | Playhead loop-wrap/contention correctness is not established by local passing tests; the historical failure used two workers | Unverified | Medium | `bridge.js:1288`, `1350`; `main.rs:5712-5725`; #366 CI record | Loop wrap under forced long tasks; runner-specific worker counts | Possible visual stall/rewind under load | High historical, low portability | Load-sensitive frame service; clamp is per-run | Add loop-wrap monotonicity and stall-recovery tests; measure on the target Linux runner; do not infer a worker cap. |
| F7 | Physical end-to-end accuracy and iPad/Safari MIDI timestamp domain are unverified | Unverified | High | `docs/midi-timestamp-audit.md`; #366 limitations | Real hardware loopback / iPad diagnostics | Unknown physical bias | Low | No hardware in automation | Execute §12 protocols; record device/browser/route/version. |
| F8 | Metronome scheduling correctly uses the audio timeline with look-ahead and a direct first step | Confirmed strength | Low | `bridge.js:1071-1078`, `1118-1130`, `1174-1219` | Source trace | Robust to main-thread stalls once scheduled | High | Audio thread is the clock | Preserve; keep scheduling-lead assertions per click. |
| F9 | Correlation→fallback transition can move the presented projection by ~8.5 ms | Plausible risk | Low | `bridge.js:847-859`; #75 record | Force `getOutputTimestamp` unusable (existing playhead-projection test) | Small visual jump, clamped; not scoring | Medium | Two different estimates of the same output time | Keep the residual diagnostic and no-rewind test; measure on WebKit devices. |
| F10 | Calibration corrects only a constant offset | Confirmed limitation | Low | `main.rs:706-792`, `6920` | Injected jitter/drift experiment | Residual variable error remains | High | Median-based constant estimator | Report residual dispersion; do not claim it fixes jitter or drift. |

## 10. Proposed timing accuracy specification

These tolerances are **proposals to be validated**, not product thresholds, and
they do not change the existing 20/60/100 ms scoring windows. Separate budgets
are required because the three outputs have different physical paths.

| Budget | Metric | Proposed target | Rationale |
|---|---|---|---|
| **Metronome (audio output)** | Scheduling lead at dispatch | Always > 0 and ≥ one audio render quantum (e.g. 2.67 ms at 48 kHz/128 frames) | A negative lead means a click is scheduled in the past. |
| | Audible onset error vs scheduled audio time (loopback) | median ≤ 5 ms, p95 ≤ 10 ms, max ≤ 20 ms | Constant device latency is measurable and removable; 10 ms is well inside rhythmic fusion but detectable on transients. |
| | Drift | ≤ 1 ms/minute | Tone.Transport should not drift; a larger value indicates a clock or scheduling defect. |
| **Scoring (input assessment)** | Internal timestamp error (same clock) | ≤ 2 ms | Conversion arithmetic should be near-exact; this is a software budget. |
| | Signed bias after calibration | \|median\| ≤ 10 ms | Below the 20 ms Perfect boundary; leaves margin for human variability. |
| | Absolute error (controlled on-time input) | p95 ≤ 20 ms, p99 ≤ 40 ms, max ≤ match window | Explicit tail budget rather than hiding a max in a p95. |
| | Delivery robustness | 100% accepted for receipt delay ≤ 32 ms; documented fail-closed behaviour above it until a policy is agreed | Matches the current derived contract. |
| | False Late/Missed at exact boundaries | 0 at ±(20/60/100 ms) ± 0.1 ms | Boundary behaviour must be exact. |
| **Playhead (visual)** | Position error vs audio timeline | p50 ≤ 8 ms, p95 ≤ 16.7 ms (one frame), max ≤ 50 ms | Presentation may trail by a frame but must not become a second clock. |
| | Monotonicity | Non-decreasing within a run except explicit seek/loop restart | A backward step is a visible rewind. |
| | Recovery after a long task | ≤ 1 frame | The projection already anchors at callback time when late. |
| | Frame interval | p95 ≤ 1.1 × refresh, no sustained > 2 frames | Separate performance budget; do not mix with correctness. |

Report median, p95, p99, max, signed bias and sample count per condition. A
p95-only claim is insufficient near a boundary.

## 11. Regression test plan

1. **Cold/warm origin (F1):** minimal pass-through source, no profiling loop;
   assert origin provenance and reconciliation after C2 becomes usable; cover
   cold/warm, count-in/no count-in, tempo/seek/loop/handoff, and two audio
   routes. Assert an explicit invariant, not a hard-coded 60 ms.
2. **Delivery ordering (F2):** matrix of receipt delays (0, 8, 16, 32, 33, 64,
   150 ms) × ordering (hit callback before tick / after tick) × density
   (single, simultaneous, sixteenths). Assert accepted at ≤32 ms, documented
   outcome above it, never reopened settled notes, and no score corruption.
3. **Boundary classification:** exact ±20/60/100 ms and ±0.1 ms around each,
   early/late, dense subdivisions, repeated notes, simultaneous instruments.
4. **Lifecycle origin continuity:** pause/resume, restart, seek, bar repeat,
   continuous loop, adaptive handoff; assert expected targets remain continuous
   and iteration identity is stable.
5. **Tempo change (F3):** change tempo mid-run and during count-in; assert
   `run_start_ms` and scorer origin agree or are explicitly rebased, and that
   feedback positions match.
6. **Calibration (F4):** known injected offsets, sign, persistence, device
   change, dispersion and outlier rejection; assert it cannot silently apply a
   different device's offset.
7. **Playhead (F6):** loop-wrap monotonicity, forced long task, missed frame,
   fallback/recovery, background/foreground; separate correctness assertions
   from frame-pacing budgets.
8. **Physical loopback (manual, §12):** not a CI substitute.

## 12. Real-device measurement protocols

### Desktop browser

1. Record OS/browser/version, audio interface, sample rate, buffer size, MIDI
   device, connection, calibration offset and audited SHA.
2. Loop a metronome click and a pad strike into the same audio interface (MIDI
   out→in cable or piezo→interface) and record both channels.
3. Cross-correlate click and strike onsets. Report signed error, median, p95,
   p99, max and drift over ≥200 hits at 60/120/180 BPM, cold and warm, count-in
   on/off, and under a controlled main-thread load.
4. Repeat after an audio-route change and after calibration. Compare the
   suggested offset with the measured offset.
5. Measure display presentation separately (high-speed camera or photodiode),
   never by assuming rAF time equals photons.

### iPad / Safari

1. Record exact iPad model, iPadOS, Safari, WebMidi.js version (the audit line),
   connection (USB/Lightning/network/Bluetooth), audio route and sample rate.
2. Open Settings → MIDI diagnostics; capture `Δreceipt`, any `⚠ stamp-domain`,
   missing stamps, monotonicity violations and burst runs.
3. Use a USB-C audio interface for loopback where possible; otherwise record
   the speaker output and the pad acoustically with a camera/recorder and mark
   the result as an acoustic estimate.
4. Repeat across lock/unlock, route change and foreground/background.
5. Explicitly mark every unavailable measurement as unverified. This audit had
   no iPad.

### Physical limitations

Even a loopback measures the interface's electrical path, not the perceived
attack of a drum sample through speakers. Acoustic and display measurements
need separate equipment. Human timing variability must be estimated from many
hits, not from a single "perfect" strike.

## 13. Prioritised follow-up issues

1. **P1:** Reconcile the scoring origin with the output-clock correlation after
   cold start. Add origin provenance (source, cold/warm, re-anchor event) and
   tests. Do not add a universal offset or startup sleep.
2. **P1:** Define and test the input delivery/ordering contract. Retain event
   time, measure receipt delay, and decide a non-fatal handling path for
   delayed on-time events without reopening settled notes.
3. **P2:** Calibration lifecycle: bind offsets to device/route identity,
   re-calibrate on change, and validate the sign with known injected offsets.
4. **P2:** Playhead contention correctness tests (loop wrap, settling,
   timeouts) separate from runner-specific frame pacing.
5. **P2:** Physical measurement campaign (desktop loopback, iPad/Safari
   diagnostics) to establish or refute F7.
6. **P3:** Tempo-change origin/retime consistency (F3).
7. **P3:** Background/foreground and long-session timing metrics shared with
   #348.

## 14. Limitations and unanswered questions

- No new browser run, audio capture or MIDI hardware measurement was performed
  in this audit. Cold-start magnitudes and the 150 ms delivery observation are
  retained from #366 on a different host; they were **not** re-measured here.
  The committed #366 appendix retains records and per-hit data but not the full
  diagnostic generator source, so exact re-execution requires rebuilding the
  described diagnostic.
- Only three focused late-delivery tests were run. No full suite, performance
  run or physical-device test is claimed.
- `getOutputTimestamp()` agreement is not physical proof; the cold/warm contrast
  is an internal software observation.
- The tempo-change origin divergence (F3) is source-derived and untested.
- Whether calibration masks the cold-start error is unanswered.
- iPadOS/Safari MIDI timestamp domains, real output latency, display latency
  and acoustic onset remain unverified.
- Long-session drift and resource effects belong to #348 and were not measured.
- The proposed tolerances are engineering hypotheses informed by the existing
  windows and typical perceptual scales; they require device data before being
  adopted.

## 15. References

- [Web Audio API — `getOutputTimestamp`](https://www.w3.org/TR/webaudio/#dom-audiocontext-getoutputtimestamp)
- [Web MIDI API — `MIDIInput`](https://www.w3.org/TR/webmidi/#midiinput)
- [Independent validation report (#366)](timing-sensitive-browser-test-independent-validation.md)
- [Independent validation evidence (#366)](timing-sensitive-browser-test-independent-validation-evidence.md)
- [Playhead clock projection (#75)](playhead-clock-projection.md)
- [Physical MIDI wrapper timestamp audit (#41)](midi-timestamp-audit.md)
- [Scoring policy v4](scoring-policy-v4.md)
- [Reproducible evidence for this audit](timing-accuracy-investigation-347-evidence.md)
