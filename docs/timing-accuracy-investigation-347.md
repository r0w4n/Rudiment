# Timing accuracy, master clock and synchronisation (issue 347)

Status: **investigation only.** No production code, scoring threshold,
dependency or workflow was changed. This report establishes a source-backed
timing map, independently reproduces the two P1 findings carried from
[PR #366](https://github.com/r0w4n/Rudiment/pull/366), corrects two errors in
the earlier revision of this investigation, and proposes a measurable
specification and regression plan for independent validation before
remediation.

- **Source revision audited:** `7b0a067dcc3997b02fa0d90a01bf54fd571e2aca`
  (main, 13 December 2026). The PR branch base
  `eb570767ce56cd3fff2426cbafa7c12f5bf23523` has an identical source tree, and
  automation merges of main into the branch have not changed the cited timing
  files: `git diff 7b0a067 92c7dfe -- web/js/bridge.js web/src/main.rs
  crates/core/src/lib.rs` is empty. The #347 documentation commits do not touch
  `web/`, `crates/`, manifests or lockfiles. All line references are valid at
  both revisions.
- **Environment of this audit:** Apple M4, 16 GiB, macOS 26.6.2, Node 22.23.1,
  Rust 1.99.1, Trunk 0.22.1, Playwright 1.65.0, headless Chrome 158.0.8127.109.
  Synthetic Web MIDI input; no physical MIDI pad, audio interface, iPad or
  acoustic measurement. Physical latency remains unverified.
- **New measurements:** 16 cold/warm origin runs, 16 real-app delivery runs, 16
  calibration runs, 8 tempo/pause runs, an external core delivery harness, four
  playhead regressions, the full core suite and the calibration unit suite. See
  the [evidence appendix](timing-accuracy-investigation-347-evidence.md).
- **Companion:** #348 owns time-dependent degradation and resource lifecycle;
  this report owns timing correctness, architecture, calibration and scoring
  contracts. #348's 60-minute soak was running for part of this audit; no
  browser diagnostics were run concurrently with it.

## 1. Verdict

The architecture has one authoritative musical clock (Tone.Transport, rendered
by the Web Audio thread) and a coherent event-time scoring engine. Those are
real strengths. The audit confirms:

1. **Cold-start origin pinning (F1) is a confirmed, measured internal
   inconsistency.** The scoring origin is computed once from `perfAt(...)`
   while `getOutputTimestamp()` is still unusable. On this host the native
   correlation became usable about 21 ms after the first metronome source
   started, but the origin had already been pinned from the fallback and is not
   reconciled. The stored first click was 33–38 ms earlier than a later
   projection without count-in (20–40 ms with count-in); warm starts were
   within 0.27 ms. A correctly stamped hit dispatched at the true audible time
   was judged **Good with +27 to +41 ms error** instead of Perfect (one at exactly +20 ms stayed Perfect at the inclusive boundary). Pause/resume
   re-pins the origin and reduced the residual to +1 to +5 ms.
2. **The delivery-rejection inequality in the earlier revision was wrong.**
   The event time uses the *signed* calibration `C`, while the watermark clamps
   it to `max(C, 0)`. The correct rejection condition is
   `T − E > G + max(C, 0) − C`: 32 ms for `C ≥ 0`, but `32 + |C|` for negative
   calibration. The core harness confirms 77 ms at `C = −45` and 32 ms at
   `C = 0` or `+45`. The real app confirms the 32 ms warm boundary (32 ms
   accepted, 64 ms stops scoring) and the interaction with F1: a cold origin
   error of ≈35 ms raises the effective tolerance to ≈67 ms, so 64 ms was
   accepted cold but stopped the run warm. The 150 ms stop from #366 was
   reproduced.
3. **Calibration is not a pure device offset.** With injected ±40 ms and a warm
   clock the suggested offset was exactly ±40 ms. Cold calibration added 6–12 ms
   of clock-reference error to the saved offset. It masks part of F1, not all of
   it, and a cold-saved offset later applied to a warm run shifts hits early by
   that amount.
4. **The tempo-change origin hypothesis (F3) is much smaller than proposed.**
   After a 60→120 BPM change and resume, an on-time hit measured +13 to +14 ms,
   versus +1 to +5 ms for a pause/resume control. It is a real ≈10 ms residual,
   not a large divergence, and remains inside the Perfect window.

Neither P1 finding is evidence of a wrong musical threshold or of a physical
latency number. Calibration identity, output latency and the display path still
require real-device measurement.

## 2. Clock and timebase map

Every timing value in the app belongs to one of these domains. There is no
wall-clock clock in the musical path.

| # | Clock / domain | Produced by | Unit and epoch | Used for | Code at audited revision |
|---|---|---|---|---|---|
| C1 | AudioContext rendering clock (`currentTime`) | Web Audio | seconds, context origin | Audio scheduling, fallback output time | `web/js/bridge.js:849` |
| C2 | Output timestamp pair (`getOutputTimestamp()`) | Web Audio | `{contextTime: s, performanceTime: ms}` correlated estimate | Preferred output-time projection | `web/js/bridge.js:847-855` |
| C3 | `performance.now()` | Browser | ms, performance time origin | rAF comparison, MIDI receipt diagnostic, missing-stamp fallback, calibration, visual arming | `web/js/bridge.js:1259`, `2559`; `web/src/main.rs:7415-7419` |
| C4 | `MIDIMessageEvent.timeStamp` (forwarded by WebMidi.js 3.3.1) | Browser Web MIDI | ms, nominally the performance time origin (DOMHighResTimeStamp) | Authoritative hit event time in scoring | `web/js/bridge.js:2552-2566`; `web/src/main.rs:7414-7427` |
| C5 | Tone.Transport ticks / PPQ / seconds | Tone.js 15.1.22 | musical beats, audio-time scheduled | Musical clock, clicks, note onsets, playhead | `web/js/bridge.js:238-244`, `1009-1228` |
| C6 | Animation-frame timestamp | `requestAnimationFrame` | ms, performance origin | Presented playhead projection | `web/js/bridge.js:1253-1275` |
| C7 | Rust session timeline | `rudiment-core` f64 ms | ms, `origin_ms + elapsed_ms_at_beat(...)` | Expected-note targets, watermark, judgements | `crates/core/src/lib.rs:1029`, `1144-1166` |
| C8 | Persisted settings / results | localStorage / IndexedDB | wall-clock only for storage metadata | Survives reloads | `web/src/main.rs:5156-5158`, `7733-7735` |

Conversions:

- Correlated output time: `output = contextTime + (now - performanceTime) / 1000`
  (`web/js/bridge.js:852`).
- Fallback output time: `currentTime - outputLatency` (`web/js/bridge.js:849`).
- Inverse projection: `perfAt(audioTime) = now + (audioTime - outputTime(now)) * 1000`
  (`web/js/bridge.js:861-864`).
- Musical beat at output time:
  `transport.getTicksAtTime(outputTime(now)) / transport.PPQ`
  (`web/js/bridge.js:238-244`).
- Calibrated event time: `E - C` with signed `C` (`web/src/main.rs:6920`).
- Watermark: `min(origin + elapsed(beat), now) - max(C, 0) - 32`
  (`web/src/main.rs:5727-5732`; retained ledger `:5555`).

The Web Audio specification describes `getOutputTimestamp()` as a correlated
estimate, not a guarantee of physical output latency
([Web Audio §getOutputTimestamp](https://www.w3.org/TR/webaudio/#dom-audiocontext-getoutputtimestamp)).
The Web MIDI specification defines the event timestamp at system receipt, not
at handler execution ([Web MIDI §MIDIInput](https://www.w3.org/TR/webmidi/#midiinput)).
Those two facts underlie the delivery analysis in §6.2.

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
scheduling callbacks may be late. This is the correct separation, and it is a
confirmed strength (F8).

### 3.2 Scoring origin and the expected-note timeline

For a fresh run, `runPerformance = perfAt(transportStart + countInSeconds)`
(`web/js/bridge.js:1076`) is passed to Rust through `onFrame` (`:1246`). Rust
derives the session origin at
`session_start = start - elapsed_ms_at_beat(offset, bpm, tempo_map)`
(`web/src/main.rs:5653-5654`, `2799-2806`). The incremental scorer builds every
expected target as `origin_ms + elapsed_ms_at_beat(beat, bpm, tempo_map)`
(`crates/core/src/lib.rs:1029`). The origin is then pinned for the run: later
frames recompute `session_start` from the same `start` and the current tempo map,
not from the current output correlation. Pause/resume explicitly rebases it
(`web/src/main.rs:5655-5662`).

The cold-start hazard is precisely here: `perfAt` is evaluated once, before C2
is usable, and the later, usable correlation is used by `elapsedTransportBeats`
for playback and the playhead but never flows back into the scoring origin.

### 3.3 MIDI input to scoring

The WebMidi.js listener forwards the browser's `event.timestamp` unchanged and
records `receiptMs = performance.now()` separately
(`web/js/bridge.js:2552-2566`). Rust calls `midi_hit` with the wrapper timestamp,
falling back to `performance.now()` only when it is absent
(`web/src/main.rs:7414-7427`). `hit_input` subtracts the saved calibration
(`:6920`) and submits the event to the retained or active scorer (`:6978-6983`).
On each transport frame the watermark advances:

```
watermark = min(session_start + elapsed_ms_at_beat(beat), now)
            - max(latency_ms, 0) - 32 ms
```

(`web/src/main.rs:5727-5732`; the retained boundary ledger uses
`now - max(latency_ms, 0) - 32` at `:5555`; the constant is `:547`). The core
rejects an event whose calibrated time is strictly behind the watermark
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
The four existing playhead/clock regressions in the evidence appendix pass,
including delayed-frame recovery and correlation fallback/recovery.

### 3.5 Calibration

The audio-led calibration schedules 4 count-in clicks and 12 woodblock cues at
80 BPM on the audio clock, projecting cue times with `perfAt`
(`web/js/bridge.js:1382-1403`). Rust matches a snare note-on to the nearest open
cue within ±300 ms (`web/src/main.rs:560-567`, `706-719`), records
`error_ms = timestamp_ms - cue.time` (`:725`), rejects outliers with median +
scaled MAD and returns the median retained error (`:750-792`). A positive offset
means the device/player was **late**; it is applied by subtracting it from hit
timestamps (`:6920`). That sign convention is internally consistent. The offset
is persisted in settings and MIDI profiles (`:7403`, `7733-7735`).

Because cue times are projected with the same `perfAt`, a cold-start calibration
inherits part of the clock-reference error into the saved offset. §8 measures
that contamination.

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
                    │  (pinned; never reconciled with later C2)
                    ▼                                         │
  Rust origin = start - elapsed(offset)                        │
       │                                                      │
       ├── expected target = origin + elapsed(beat)            │
       ├── watermark = min(origin + elapsed(beat), now) - max(C,0) - 32 ms
       │                                                      │
  MIDI event timestamp ──► calibrated = timestamp - C ─────────┘
       │                         │
       │                         ▼
       │                 IncrementalScorer.observe
       │                 reject if calibrated < watermark
       ▼
  receiptMs (diagnostic only)

  rAF timestamp ──► presented playhead ──► notation / highway / beat dots
```

## 5. Software-observable latency and error budget

These are separate quantities and must not be added into one "latency" number.
Rows marked *inherited* are quoted from prior records; rows marked *new* were
measured in this audit (§6 of the evidence appendix). All are internal software
observations.

| Quantity | Observable in software? | Value / bound | Source |
|---|---|---|---|
| Metronome scheduling horizon | Yes | 100 ms look-ahead, 50 ms update interval | Tone defaults used at `bridge.js:1074` |
| C2 usable after first source start, cold | Yes (internal) | 20.4–21.6 ms (4/4) | **new**, §6.2 |
| First-click origin vs later projection, cold, no count-in | Yes (internal) | +32.9 to +38.2 ms | **new**, §6.1 |
| Same, cold, one-bar count-in | Yes (internal) | +19.8 to +40.3 ms | **new**, §6.1 |
| Same, warm | Yes (internal) | −0.08 to +0.15 ms | **new**, §6.1 |
| Same, cold (prior session) | Yes (internal) | +58.6 to +61.4 ms | inherited, #366 |
| Controlled on-time hit error, cold | Yes (via judgement) | +20 to +41 ms (one Perfect at the 20 ms boundary, the rest Good) | **new**, §6.1 |
| Controlled on-time hit error, warm | Yes | 0 ms (Perfect, 8/8) | **new**, §6.1 |
| Correlation vs context fallback residual | Yes (internal estimate) | p50 4.13 ms, p95 8.51 ms, max ≈8.5 ms | inherited, #75 |
| rAF callback delay | Yes | p50 0.70 ms, p95 1.00 ms, max ≈1 ms | inherited, #75 |
| Presented vs callback-sampled playhead | Yes (position) | 0.26 px p50, 0.38 px p95, <0.5 px max | inherited, #75 |
| MIDI wrapper timestamp → receipt | Yes (diagnostic only) | Not retained as a distribution | `bridge.js:2559` |
| Delivery backlog rejected, `C ≥ 0`, origin correct | Yes (derived + app) | >32 ms; 32 accepted, 64 rejected | **new**, §6.3, §6.4 |
| Delivery backlog rejected, `C < 0`, origin correct | Yes (derived + core) | >32 + \|C\| (77 ms at −45) | **new**, §6.4 |
| Effective backlog rejected, cold origin error Δ | Yes (app) | ≈32 + Δ; 64 accepted at Δ ≈ 35 | **new**, §6.3 |
| Calibration contamination, cold | Yes | +6 to +12 ms added to the saved offset | **new**, §6.5 |
| Controlled-hit error, core baseline | Yes | 0 ms exact at zero injected error; ±30 ms jitter p95 28.7, max 30.0; ±2 ms/min drift recovered exactly; 5% +80 ms outliers Late (one missed+extra at 120 BPM sixteenths) | **new**, evidence §6.8 |
| Calibration recovery, warm | Yes | Exact injected ±40 ms | **new**, §6.5 |
| Tempo-change residual over pause/resume | Yes | ≈+10 ms (13–14 vs 1–5) | **new**, §6.6 |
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

## 6. Independent validation of the P1 findings

### 6.1 P1: cold-start origin and correlation

**Prior evidence (#366).** Four minimal cold-start samples compared the stored
first-click performance time with a later native output-clock projection of the
same audio target: +58.976, +61.366, +59.657 and +58.569 ms. Four warmed samples
differed by at most 0.03 ms. At cold first source start the native pair was
`{contextTime: 0, performanceTime: 0}` with output latency zero; later the pair
was usable with 24 ms output latency. These are inherited, not re-executed.

**New measurements (this audit, §6.1–6.2 of the evidence appendix).**

- The native pair became usable **20.4–21.6 ms** after the first metronome
  source started (4/4), with `outputLatency` moving from 0 to 24 ms. Before
  that it was `{0, 0}`.
- The stored first practice click differed from the later beat-derived origin by
  **+32.9 to +38.2 ms** cold without count-in, **+19.8 to +40.3 ms** cold with a
  one-bar count-in, and **−0.08 to +0.15 ms** warm (4 runs per cell).
- A correctly stamped hit dispatched at the true audible time was judged
  `good +33/+36/+38` cold (and `perfect +20`, `good +32/+27/+41` with count-in),
  versus `perfect 0` in all eight warm runs.

**Source mechanism (independently traced).**

1. `outputTime` prefers the correlated pair only when `performanceTime > 0`,
   `contextTime` is finite and non-negative, and the pair is within 1 s of
   `now`; otherwise it returns `currentTime - (outputLatency || 0)`
   (`web/js/bridge.js:847-859`).
2. `runPerformance` is computed once with `perfAt` (`:861-864`, `:1076`) and
   passed to Rust (`:1246`). Rust pins it as the session origin
   (`web/src/main.rs:5653-5654`).
3. Later frames still call `elapsedTransportBeats`, which uses the **current**
   `outputTime` (`web/js/bridge.js:238-244`), and the playhead uses that path
   (`:1273-1275`). Scoring targets use the pinned origin
   (`crates/core/src/lib.rs:1029`).

**Root cause (source-supported, now measured).** Pinning the origin from the
fallback during the first ~21 ms leaves a constant origin offset relative to
later correlated playback. It is not corrected on subsequent frames, so it
lasts for the run unless a pause/resume rebases the origin or a new run starts.

**Direction and impact.** The stored first click is *earlier* than the later
projection. Expected targets are therefore earlier than the audible grid,
biasing an on-time hit toward Late. Most measured errors (+27 to +41 ms) exceed
the 20 ms Perfect window; one at exactly +20 ms stayed Perfect at the inclusive
boundary. On the #366-scale discrepancy (≈60 ms) they would sit at the
60 ms Good/Late boundary. The playhead can remain visually correct because it
uses the current correlation; that is why this is an internal inconsistency
rather than a display bug.

**Does calibration mask it?** Partially. Cold calibration absorbed +6 to +12 ms
into the saved offset (§8), not the full origin error. It does not fix the
origin, and the absorbed amount is then subtracted from later warm hits.

**Count-in, pause, restart, seek, tempo, audio lifecycle.**

- Count-in: the discrepancy persists (+19.8 to +40.3 ms), with a wider spread
  because the direct first practice step is scheduled slightly later than
  `runPerformance` and the correlation may have partly recovered by then.
- Pause/resume: resume rebases the origin and the scorer
  (`web/src/main.rs:5655-5662`); a controlled hit after resume was +1 to +5 ms.
  So resume *changes* (largely corrects) the discrepancy.
- Restart/seek: a new run re-pins the origin from the then-current correlation;
  once warm it should be correct. This is source-derived, not separately
  measured; seek/restart correctness is covered by existing lifecycle tests.
- Tempo: a tempo change pauses, retimes and resumes; the measured post-resume
  error was +13 to +14 ms versus the +1 to +5 ms control (§6.6). Tempo does not
  remove the cold error.
- Cold versus warm audio context: the effect exists only when C2 is unusable at
  origin pinning; after a warm start it is absent (8/8 warm runs at 0 ms).

No arbitrary startup sleep or universal 60 ms correction is justified: the
measured magnitude differs between sessions (33–38 here vs 58.6–61.4 in #366),
and a fixed offset would corrupt warm runs.

### 6.2 P1: event time versus delivery time

**Corrected contract.** Let `E` be the event timestamp, `C` the signed
calibration, `T = min(origin + elapsed(beat), now)` the musical-now term and
`G = 32 ms`. The watermark is `W = T − max(C, 0) − G`; the event is submitted as
`E − C` and rejected when `E − C + 1e−6 < W`. Therefore:

```
T − E > G + max(C, 0) − C
```

- `C ≥ 0` (including zero): 32 ms.
- `C < 0`: `32 + |C|` ms.

The earlier revision claimed calibration always cancels. That is true only for
non-negative calibration. Negative calibration shifts event times later without
moving the watermark, tightening the effective backlog limit. The external core
harness measured 77 ms at `C = −45`, 64 ms at `C = −32`, and 32 ms at
`C = 0` or `+45`, with exact boundaries accepted.

**Effective threshold with a cold origin.** If the origin is early by `Δ`, the
watermark is early by `Δ`, raising the tolerated backlog to
`G + max(C,0) − C + Δ` (§5.2 of the evidence appendix). This was confirmed in the
real app: with `C = 0`, a 64 ms backlog was accepted cold (`Δ ≈ 35`) and stopped
the run warm. 150 and 250 ms stopped the run in both states; 32 ms was accepted
at the inclusive boundary in both.

**Deterministic reproduction.** `cargo test -p rudiment-core --locked
late_delivery` passed 3 tests, including
`v4_retained_ledger_rejects_late_delivery_behind_its_watermark`, which advances
the watermark to 3751.0 ms and observes a 3750.9 ms event: the result is
`LateDelivery`, the note stays a single decision and finishes as missed
(`crates/core/src/lib.rs:4658-4689`). This is software-contract evidence, not a
physical measurement.

**Genuine late strike versus delayed delivery.** From the timestamp alone they
are indistinguishable. `receiptMs` exists only in diagnostics
(`web/js/bridge.js:2559`) and is not part of the scoring decision. Preserving the
event timestamp is correct (a late strike must stay late); the open question is
how to handle an on-time event whose *delivery* was delayed. The current answer
is fail-closed: stop rather than reopen settled notes
(`web/src/main.rs:5791-5799`). That protects data integrity but costs the rest
of the practice attempt.

**Policy assessment.** Fail-closed is appropriate as an integrity default: a
backlog that exceeds the watermark can hide events for notes already settled, and
reopening them would rewrite confirmed results. A less disruptive policy could
*quarantine* the late event: do not reopen settled notes, do not abort, record
the event as undelivered/late for diagnostics, and continue if the affected note
is still open. That would preserve scoring integrity for settled notes while
avoiding a full attempt abort. It requires an explicit product decision and a
deterministic test matrix; no change is proposed as part of this investigation,
and no threshold is widened.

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
- **Frame pacing:** measured separately, owned by #348. The historical CI log
  shows the 49.9 ms p95 failure running with **two** workers; a two-worker cap is
  therefore not proof of reliability. #348's soak and performance evidence should
  be used for pacing, not this report.

The existing delayed-frame and fallback/recovery regressions passed here
(evidence §4.4). Loop-wrap monotonicity under sustained contention remains
unverified (F6).

## 7. Lifecycle audit

| Transition | What the code does | Timing consequence / risk |
|---|---|---|
| Count-in | `countBeats` converts to `countInSeconds`; origin is set at `transportStart + countInSeconds` (`bridge.js:1059`, `1076`) | Cold origin error persists (measured 20–40 ms); first downbeat may be struck up to one match window early and still score (`main.rs:2783-2785`, `6945-6968`) |
| Start | Transport starts at an explicit audio time; origin pinned (`bridge.js:1071-1078`, `1226-1228`) | Cold-start correlation may be unusable (§6.1) |
| Stop | `flushPendingTick`, stop transport at current audio time, cancel, clear observers (`bridge.js:979-996`) | Avoids scoring state loss and look-ahead bleed |
| Pause | Settles pending tick, preserves origin in `paused_run_start_ms`, freezes displayed position (`main.rs:6251-6316`) | A straggler frame is ignored while paused (`:5529-5531`) |
| Resume | `session_start` recomputed; observed hits and scorer rebased (`main.rs:5655-5662`; `lib.rs:1196-1219`) | Re-pins the origin to the current correlation; measured residual +1 to +5 ms |
| Restart / reset | Clears scorer, drain, presentation and origin (`main.rs:6368-6396`) | Clean state; new origin from current correlation |
| Seek / bar selection | New run at an offset; origin can legitimately be negative (`main.rs:2774-2776`, `2799-2806`) | Negative origin is deliberate; covered by existing tests |
| Loops / bar repeats | Continuous loops keep one scorer across iterations; repeat-bar attempts create a new attempt and rebase accepted hits to the canonical origin (`main.rs:5920-5997`) | Boundary routing uses expected identity and event time (`:6909-6941`) |
| Tempo change | `retime_tempo_map` at the current beat; `scorer.retime` moves unconfirmed targets; `set_audio_tempo` (`main.rs:6471-6507`; `lib.rs:1168-1194`) | Playback pauses; resume rebases. Measured +13/+14 ms vs +1/+5 ms pause control. `scorer.retime` keeps the scorer origin, while `run_start_ms` is recomputed from the new map; the measured divergence is small but real. Pre-start adjustment in `bridge.js:1005` uses `performance.now()` directly, a mixed-clock path. |
| Subdivision | Affects click grid and visual arming only (`bridge.js:1059`, `1118-1130`, `1219`) | Should not change scoring; no new scoring effect measured |
| Adaptive handoff | Successor adopts the running transport; `runPerformance` is the boundary's exact performance time; previous ledger drains (`bridge.js:1020-1056`; `main.rs:5999-6018`; `lib.rs:1079-1087`) | Preserves one clock and completed decisions; the boundary hit is routed by attribution |
| Background / foreground | rAF stops while audio continues; a late frame anchors at callback time (`bridge.js:1274`) | Recovery is one frame by construction; pending callbacks and scoring backlog need measurement |

## 8. Calibration audit

- **What it measures:** the player's snare strikes against audio-scheduled cue
  times projected into performance time. It is an input+output *constant*
  offset estimate, not a clock correction.
- **Sign convention:** `error = hit - cue`; positive means late; the saved
  offset is subtracted from every hit (`main.rs:725`, `6920`). Consistent, and
  confirmed by unit tests that expect `+45` for late and `-60` for early
  (`main.rs:917-920`); all 13 calibration unit tests pass.
- **Robustness:** 10 measured beats, ±300 ms windows, median + scaled-MAD
  outlier rejection, quality gate for consistency (`main.rs:560-567`,
  `750-792`).
- **Cold vs warm contamination (new):** with injected ±40 ms, warm calibration
  returned exactly ±40 ms. Cold calibration returned +46 to +48 ms for +40 and
  −30 to −34 ms for −40, i.e. +6 to +10.5 ms of clock-reference error (one run
  12.4 ms) added to the saved offset. Cue projection uses `perfAt` at scheduling
  time, so an unusable C2 at that moment biases all cues.
- **Consequence:** a cold calibration partly masks F1 but leaves a spurious
  offset that later warm runs subtract, shifting hits early. This is a
  calibration-lifecycle risk, not just a startup artifact.
- **What it cannot correct:** variable jitter, clock drift, cold-start origin
  changes, display latency, or a wrong MIDI timestamp domain. It cannot
  distinguish an on-time strike delivered late from a late strike.
- **Persistence risk:** the offset is stored per settings and per MIDI profile
  (`main.rs:7403`, `7733-7735`) but is not tied to an audio route or device
  identity. A headphone/interface change can silently invalidate it.
- **Unverified:** whether the physical sign matches the software sign on real
  hardware; device/route-change behaviour; iPad timestamp domains.

## 9. Findings

Classification: **confirmed** = source plus deterministic test or measurement
of the stated mechanism; **plausible risk** = source-supported but not measured;
**unverified** = requires hardware or a new experiment. Severity is about user
impact if the condition occurs, not its measured incidence.

| ID | Finding | Class | Severity | Evidence | Reproduction | Impact | Confidence | Root cause | Proposed remediation / verification |
|---|---|---|---|---|---|---|---|---|---|
| F1 | Cold-start scoring origin pinned from fallback and never reconciled with later output correlation | **Confirmed, measured** | High | `bridge.js:847-864`, `1076`, `1246`; `main.rs:5653-5654`; `lib.rs:1029`; evidence §6.1–6.2 | `rudiment-independent-clock.py` (retained in the #366 evidence appendix) or the documented #347 harness | 33–41 ms scoring bias cold on this host; ~60 ms prior session; on-time hits become Good; playhead can stay correct | High | One-shot origin pinning before C2 is usable | Re-anchor origin when C2 becomes usable, with explicit run/iteration policy and provenance diagnostics; test cold/warm/count-in/tempo/seek. No fixed offset. |
| F2 | On-time event delivered past the watermark is rejected and the attempt stops; the limit is `G + max(C,0) − C`, raised by a cold origin error | **Confirmed** (corrected) | High robustness / medium incidence | `main.rs:547`, `5727-5732`, `5555`, `5791-5799`, `6920`; `lib.rs:1127-1132`; evidence §6.3–6.4 | Core harness across signed C; app with preserved timestamp at 32/64/150/250 ms | Practice aborts; confirmed results preserved | High mechanism; low incidence | Delivery backlog outruns the watermark; negative C tightens it; cold origin error loosens it | Measure receipt-delay distribution; define a non-fatal late-input policy that never reopens settled notes; keep fail-closed integrity tests. |
| F3 | Post-start tempo change leaves a small origin/feedback divergence | **Plausible risk, measured small** | Low/Medium | `main.rs:6471-6507`, `5653-5662`; `bridge.js:1005`; `lib.rs:1168-1194`; evidence §6.6 | Tempo 60→120 during playback, resume, compare with pause/resume control | ≈10 ms residual over the control; still Perfect | Medium | `run_start_ms` recomputed from the new map while `scorer.retime` keeps the scorer origin; resume also rebases | Add a focused test asserting origin consistency across tempo changes; keep the pause/resume contract explicit. |
| F4 | Calibration can absorb clock-reference error and is stale across device/route changes | **Confirmed absorption; persistence risk** | Medium | `main.rs:6920`, `7403`, `7733-7735`, `750-792`; `bridge.js:1399`; evidence §6.5 | Cold vs warm calibration with injected ±40 ms | Cold saves +6–12 ms spurious offset; later warm runs shift early | High absorption; medium device risk | Cue times projected with the same cold `perfAt`; offset not bound to route/device | Calibrate only with a usable correlation (or record its source), bind offsets to device/route identity, prompt re-calibration, and test with known-late simulation. |
| F5 | Playhead and scoring intentionally sample different bases (rAF timestamp vs callback now) | Confirmed design | Low | `bridge.js:1273-1275`, `1321-1339` | Source trace; existing delayed-frame test passes | None if scoring never consumes the presented beat | High | Presentation vs assessment separation | Keep; add a test that no scoring path reads `presentedBeat`. |
| F6 | Playhead loop-wrap/contention correctness is not established by local passing tests | Unverified | Medium | `bridge.js:1288`, `1350`; `main.rs:5712-5725`; #366 CI record | Loop wrap under forced long tasks; runner-specific worker counts | Possible visual stall/rewind under load | High historical, low portability | Load-sensitive frame service; clamp is per-run | Add loop-wrap monotonicity and stall-recovery tests; measure on the target runner; do not infer a worker cap. Use #348 pacing data. |
| F7 | Physical end-to-end accuracy and iPad/Safari MIDI timestamp domain are unverified | Unverified | High | `docs/midi-timestamp-audit.md`; #366 limitations | Real hardware loopback / iPad diagnostics | Unknown physical bias | Low | No hardware in automation | Execute §12 protocols; record device/browser/route/version. |
| F8 | Metronome scheduling correctly uses the audio timeline with look-ahead and a direct first step | Confirmed strength | Low | `bridge.js:1071-1078`, `1118-1130`, `1174-1219` | Source trace | Robust to main-thread stalls once scheduled | High | Audio thread is the clock | Preserve; keep scheduling-lead assertions per click. |
| F9 | Correlation→fallback transition can move the presented projection by ~8.5 ms | Plausible risk | Low | `bridge.js:847-859`; #75 record | Existing playhead-projection test passes | Small visual jump, clamped; not scoring | Medium | Two estimates of the same output time | Keep the residual diagnostic and no-rewind test; measure on WebKit devices. |
| F10 | Calibration corrects only a constant offset | Confirmed limitation | Low | `main.rs:706-792`, `6920` | Injected jitter/drift experiment | Residual variable error remains | High | Median-based constant estimator | Report residual dispersion; do not claim it fixes jitter or drift. |

Strengths worth preserving: a single transport clock, audio-thread click scheduling,
event-time scoring, a presentation path that never feeds scoring, inclusive
watermark boundaries that never reopen settled notes, and a calibration
estimator with documented outlier rejection.

## 10. Proposed timing accuracy specification

These tolerances are **proposals to be validated**, not product thresholds, and
they do not change the existing 20/60/100 ms scoring windows. Separate budgets
are required because the outputs have different physical paths.

| Budget | Metric | Proposed target | Rationale |
|---|---|---|---|
| **Metronome (audio output)** | Scheduling lead at dispatch | Always > 0 and ≥ one audio render quantum (e.g. 2.67 ms at 48 kHz/128 frames) | A negative lead means a click is scheduled in the past. |
| | Audible onset error vs scheduled audio time (loopback) | median ≤ 5 ms, p95 ≤ 10 ms, max ≤ 20 ms | Constant device latency is measurable and removable; 10 ms is well inside rhythmic fusion but detectable on transients. |
| | Drift | ≤ 1 ms/minute | Tone.Transport should not drift; a larger value indicates a clock or scheduling defect. |
| **Clock reference** | Cold-start origin error at first scoring target | ≤ 5 ms (currently 33–41 ms) | The origin must agree with the correlation the playhead uses. |
| | Time until C2 is usable, cold | Recorded, not budgeted (currently ≈21 ms); re-anchor when it becomes usable | A budget on recovery time alone would allow a persistent origin error. |
| **Scoring (input assessment)** | Internal timestamp error (same clock) | ≤ 2 ms | Conversion arithmetic should be near-exact; software budget. |
| | Signed bias after calibration (warm) | \|median\| ≤ 10 ms | Below the 20 ms Perfect boundary; leaves margin for human variability. |
| | Calibration contamination (cold vs warm, same injected offset) | ≤ 2 ms (currently 6–12 ms) | Calibration should measure the device, not the clock reference. |
| | Absolute error (controlled on-time input, warm) | p95 ≤ 20 ms, p99 ≤ 40 ms, max ≤ match window | Explicit tail budget rather than hiding a max in a p95. |
| | Delivery robustness | 100% accepted for backlog ≤ `32 + max(C,0) − C` ms with a correct origin; documented fail-closed behaviour above it until a policy is agreed | Matches the corrected contract. |
| | False Late/Missed at exact boundaries | 0 at ±(20/60/100 ms) ± 0.1 ms | Boundary behaviour must be exact. |
| **Playhead (visual)** | Position error vs audio timeline | p50 ≤ 8 ms, p95 ≤ 16.7 ms (one frame), max ≤ 50 ms | Presentation may trail by a frame but must not become a second clock. |
| | Monotonicity | Non-decreasing within a run except explicit seek/loop restart | A backward step is a visible rewind. |
| | Recovery after a long task | ≤ 1 frame | The projection already anchors at callback time when late. |
| | Frame interval | p95 ≤ 1.1 × refresh, no sustained > 2 frames | Separate performance budget; do not mix with correctness. |
| **Lifecycle continuity** | Origin shift across pause/resume | ≤ 10 ms (currently 1–5 ms) | Resume must not move the musical grid. |
| | Origin shift across tempo change | ≤ 20 ms over the pause/resume control (currently ≈10 ms) | Retime must preserve expected-note alignment. |
| | Loop/repeat/seek identity | No duplicated or dropped expected note; playhead monotonic except explicit reset | Covered by existing lifecycle tests. |

Report median, p95, p99, max, signed bias and sample count per condition. A
p95-only claim is insufficient near a boundary. Every budget above is
software-observable; physical pad, audio output, display and human latency are
separate and unverified.

## 11. Regression test plan

1. **Cold/warm origin (F1):** minimal pass-through source, no profiling loop;
   assert origin provenance and reconciliation after C2 becomes usable; cover
   cold/warm, count-in/no count-in, tempo/seek/loop/handoff, and two audio
   routes. Assert an explicit invariant, not a hard-coded 60 ms.
2. **Delivery ordering (F2, corrected):** matrix of receipt delays
   (0, 8, 16, 32, 33, 64, 150 ms) × calibration (−60, 0, +45) × ordering (hit
   callback before/after tick) × density (single, simultaneous, sixteenths).
   Assert accepted at ≤ `32 + max(C,0) − C` ms with a correct origin, documented
   outcome above it, never reopened settled notes, and no score corruption.
   Include the cold-origin interaction: the same backlog can be accepted cold
   and rejected warm.
3. **Boundary classification:** exact ±20/60/100 ms and ±0.1 ms around each,
   early/late, dense subdivisions, repeated notes, simultaneous instruments.
4. **Lifecycle origin continuity:** pause/resume, restart, seek, bar repeat,
   continuous loop, adaptive handoff; assert expected targets remain continuous
   and iteration identity is stable.
5. **Tempo change (F3):** change tempo mid-run and during count-in; assert
   `run_start_ms` and scorer origin agree or are explicitly rebased, and that
   feedback positions match; compare against a pause/resume control.
6. **Calibration (F4):** known injected offsets, sign, persistence, device
   change, dispersion and outlier rejection; assert cold calibration cannot
   silently save a clock-derived offset, and that it cannot apply a different
   device's offset.
7. **Playhead (F6):** loop-wrap monotonicity, forced long task, missed frame,
   fallback/recovery, background/foreground; separate correctness assertions
   from frame-pacing budgets. Use #348 evidence for pacing.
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
3. Use a USB-C audio interface for loopback where possible; otherwise record the
   speaker output and the pad acoustically with a camera/recorder and mark the
   result as an acoustic estimate.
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
2. **P1:** Correct the delivery contract documentation and tests to
   `G + max(C,0) − C`; define and test the input delivery/ordering policy.
   Retain event time, measure receipt delay, and decide a non-fatal handling path
   for delayed on-time events without reopening settled notes.
3. **P2:** Calibration lifecycle: prevent cold calibration from saving a
   clock-contaminated offset, bind offsets to device/route identity,
   re-calibrate on change, and validate the sign with known injected offsets.
4. **P2:** Playhead contention correctness tests (loop wrap, settling,
   timeouts) separate from runner-specific frame pacing; consume #348 pacing
   evidence.
5. **P2:** Physical measurement campaign (desktop loopback, iPad/Safari
   diagnostics) to establish or refute F7.
6. **P3:** Tempo-change origin/retime consistency (F3), with a pause/resume
   control.
7. **P3:** Background/foreground and long-session timing metrics shared with
   #348.

## 14. Limitations and unanswered questions

- No physical MIDI, audio capture, iPad or display measurement was performed.
  All new measurements are internal software observations in headless Chrome.
- The cold-start magnitude is session-dependent: 33–38 ms here versus
  58.6–61.4 ms in #366 on a similar M4/Chrome environment. Neither is a
  universal constant.
- Only four playhead regressions, not the full browser suite, were run; loop
  wrap and sustained contention remain unverified (F6). No performance suite was
  run in this audit; pacing belongs to #348.
- `getOutputTimestamp()` agreement is not physical proof.
- The tempo-change residual (≈10 ms over control) is small and needs more
  samples before being treated as more than a plausible risk.
- Whether a different tempo changes the cold-start error magnitude was not
  measured; the error is in milliseconds of clock correlation, so a tempo
  dependence is not expected but is unproven.
- Background/foreground recovery and long-session drift were not measured;
  long-session behaviour belongs to #348.
- The controlled-hits baseline is core-level: it covers BPM/subdivision,
  injected offsets/jitter/drift/outliers and simultaneous instruments. A short
  browser comparison (§6.9 of the evidence) measured ≈50% main-thread occupancy:
  dispatch lateness rose to 16–19 ms, but all 18 loaded hits stayed Perfect with
  zero error and no scoring stop. Severe or sustained load remains unverified
  and is owned by #348; the browser lifecycle cases measured here are count-in,
  pause/resume and tempo change.
- Device/route-change calibration behaviour and iPad/Safari timestamp domains
  remain unverified.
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
