# Timing accuracy investigation (issue 347) — reproducible evidence

Companion to [timing-accuracy-investigation-347.md](timing-accuracy-investigation-347.md).
This appendix records the audited revision, the execution ledger, the source
index behind every claim, the arithmetic derivations, the measurements newly
executed in this audit, the prior measurements that are inherited rather than
re-executed, and the retained diagnostic generators.

## 1. Audit identity

| Field | Value |
|---|---|
| Issue | r0w4n/Rudiment #347 |
| Source revision audited | `7b0a067dcc3997b02fa0d90a01bf54fd571e2aca` (main); the PR branch base `eb570767ce56cd3fff2426cbafa7c12f5bf23523` has an identical source tree (`git diff --stat 7b0a067 eb57076 -- web crates Cargo.toml Cargo.lock package.json` is empty). Verified again at branch head `92c7dfe`: `git diff 7b0a067 92c7dfe -- web/js/bridge.js web/src/main.rs crates/core/src/lib.rs` is empty, and this document's commit adds only `docs/` |
| Delivered documentation head | `fcc776439eef975b1d82f20f7ef859f10d6c0481` plus this audit's documentation commit; `git diff --stat 7b0a067 fcc7764` shows only the two #347 documents |
| Commit date | 2026-12-13 |
| Environment | Apple M4, 16 GiB, macOS 26.6.2 (25G83), Node 22.23.1, Rust 1.99.1, Trunk 0.22.1, Playwright 1.65.0, headless Chrome 158.0.8127.109 |
| MIDI / audio hardware | None; synthetic Web MIDI input installed by the test, headless audio context |
| New measurements | 16 cold/warm origin runs, 16 app delivery runs, 16 calibration runs, 8 tempo/pause runs, one external core harness matrix, 4 playhead regressions, full core and calibration unit suites |
| Inherited prior measurements | #366 (Apple M4, Chrome 158), #75 (Linux headless Chromium 158) |
| Production code changed | None |

Numeric values from prior reports are quoted as those reports presented them.
Every value in §6 was produced in this audit on the host above. All are internal
software measurements, not physical latency.

## 2. Execution ledger

| Order | Command | Result |
|---:|---|---|
| 1 | `git diff --stat 7b0a067 eb57076 -- web crates Cargo.toml Cargo.lock package.json` | Empty: the PR base does not change source relative to main |
| 2 | `cargo test -p rudiment-core --locked late_delivery` | **3 passed, 0 failed** (§4.1) |
| 3 | `cargo test -p rudiment-core --locked` | **153 + 15 + 6 passed, 0 failed** (§4.2) |
| 4 | `cargo test -p rudiment-web --locked calibration` | **13 passed, 0 failed** (§4.3) |
| 5 | `cargo run --quiet` in an external harness depending on `rudiment-core` by path | Delivery matrix with signed calibration (§6.4) |
| 5b | `cargo run --quiet` in a second external harness depending on `rudiment-core` by path | Controlled-hits baseline, 7 conditions × 13 scenarios × 300 hits (§6.8) |
| 6 | `npx playwright test -c tests/e2e/_diag347.config.ts -g "diag347 origin" --workers=1 --repeat-each=4 --retries=0` | **16 passed** (§6.1, §6.2) |
| 7 | same, `-g "diag347 delivery" --repeat-each=2` | **16 passed** (§6.3) |
| 8 | same, `-g "diag347 calibration (cold\|warm)" --repeat-each=4` | **16 passed** (§6.5) |
| 9 | same, `-g "diag347 pause" --repeat-each=4` | **4 passed** (§6.6) |
| 10 | same, `-g "diag347 tempo" --repeat-each=4` | **4 passed** (§6.6) |
| 10b | `npx playwright test -c tests/e2e/_diag347.config.ts -g "diag347 main-thread load" --workers=1 --repeat-each=3 --retries=0` | **6 passed** (§6.9) |
| 11 | `npx playwright test tests/e2e/performance-correctness.spec.ts tests/e2e/playhead-projection.spec.ts tests/e2e/rudiment.spec.ts -g "buffered output and calibrated\|dense MIDI traffic and a delayed frame\|output-time correlation falls back\|past unplayed notes" --workers=2 --retries=0` | **4 passed** (§4.4) |
| 12 | No physical loopback, iPad/Safari, camera/display, soak or heap profiling | Not attempted; see §9 |

Harness-only failures are retained rather than hidden: the first origin-impact
driver passed milliseconds where `AudioBufferSourceNode.start` expects seconds
(8/8 timed out; fixed by converting); the first count-in matrix sampled a
negative count-in beat and found no expected note (fixed by waiting past beat 0);
and the first tempo driver waited for the transport to keep running after a
tempo edit, whereas production pauses the run and retimes on explicit resume
(existing contract in `tests/e2e/rudiment.spec.ts`). Those were diagnostic
defects, not application failures, and only the corrected harnesses are
reported below.

## 3. Source index at the audited revision

All paths are repository-relative; line numbers refer to the audited source
revision (§1). The source is unchanged between `7b0a067` and the PR head.

### 3.1 Clocks and conversions

| Claim | Location |
|---|---|
| Output-time correlation and fallback | `web/js/bridge.js:847-859` |
| Inverse performance projection `perfAt` | `web/js/bridge.js:861-864` |
| Transport beat at output time | `web/js/bridge.js:238-244` |
| Audible beat (adopted-run tail projection) | `web/js/bridge.js:256-260` |
| Frame dispatch tolerance (10 ms) | `web/js/bridge.js:214` |
| Presented jitter clamp (0.05 beat) | `web/js/bridge.js:223` |
| MIDI wrapper stamp + receipt capture | `web/js/bridge.js:2552-2566` |
| Missing-stamp fallback to `performance.now()` | `web/src/main.rs:7414-7427` |

### 3.2 Audio scheduling and playhead

| Claim | Location |
|---|---|
| Run start / `transportStart` / `runPerformance` | `web/js/bridge.js:1009`, `1071-1078` |
| Look-ahead and update interval consumed | `web/js/bridge.js:1074` |
| Click scheduling and visual projection | `web/js/bridge.js:1118-1130` |
| Direct first grid step and repeat | `web/js/bridge.js:1174-1219` |
| Transport start and origin assignment | `web/js/bridge.js:1226-1228` |
| Transport frame | `web/js/bridge.js:1253-1367` |
| Callback time vs rAF projection | `web/js/bridge.js:1259`, `1273-1275` |
| Presented backward clamp | `web/js/bridge.js:1285-1289` |
| Deferred scoring tick | `web/js/bridge.js:584-592`, `1321-1339` |
| Completion check | `web/js/bridge.js:1350-1366` |
| Stop / teardown | `web/js/bridge.js:979-996` |
| Visual metronome schedule/render | `web/js/bridge.js:363-409`, `492-516` |

### 3.3 Scoring origin, watermark and late delivery

| Claim | Location |
|---|---|
| Delivery grace 32 ms and scoring tail | `web/src/main.rs:547-548` |
| Session origin from `start` | `web/src/main.rs:5653-5654`, `2799-2806` |
| Pause/resume rebase | `web/src/main.rs:5655-5662` |
| Scorer creation with origin | `web/src/main.rs:5663-5675` |
| `run_start_ms` publication | `web/src/main.rs:5679-5681` |
| Active watermarks (clamped calibration) | `web/src/main.rs:5727-5732` |
| Retained-ledger watermark (clamped calibration) | `web/src/main.rs:5550-5556` |
| Stop on scoring error | `web/src/main.rs:5791-5799` |
| Expected target construction | `crates/core/src/lib.rs:1029` |
| Attribution check | `crates/core/src/lib.rs:1095-1105` |
| Observe and late-delivery rejection | `crates/core/src/lib.rs:1107-1142` |
| Watermark advance / per-note frontier | `crates/core/src/lib.rs:1144-1166` |
| `LateDelivery` payload and message | `crates/core/src/lib.rs:942-944` |

### 3.4 MIDI input, calibration and persistence

| Claim | Location |
|---|---|
| Calibration constants (2 practice, 10 measured, ±300 ms) | `web/src/main.rs:560-567` |
| Cue matching and signed error | `web/src/main.rs:706-734` |
| Median + MAD outcome | `web/src/main.rs:750-792` |
| Sign expectation in unit tests (`-60` early, `+45` late) | `web/src/main.rs:917-920` |
| Calibration applied by signed subtraction | `web/src/main.rs:6920` |
| Hit submission to active/retained scorer | `web/src/main.rs:6978-6983` |
| Count-in scorable guard | `web/src/main.rs:2783-2785`, `6945-6968` |
| Calibration cue scheduling and projection | `web/js/bridge.js:1382-1403` |
| Latency applied from guided result | `web/src/main.rs:8182-8191` |
| Latency persisted with MIDI profile | `web/src/main.rs:7403` |
| Latency loaded from settings | `web/src/main.rs:7733-7735` |

### 3.5 Lifecycle

| Claim | Location |
|---|---|
| Pause, resume marker and position settling | `web/src/main.rs:6251-6316` |
| Resume launch | `web/src/main.rs:6317-6337` |
| Reset | `web/src/main.rs:6368-6396` |
| Stop / navigation | `web/src/main.rs:6402-6429` |
| Tempo change / retime | `web/src/main.rs:6471-6507` |
| Retime map construction | `web/src/main.rs:2626-2662` |
| Scorer retime (keeps origin) | `crates/core/src/lib.rs:1168-1194` |
| Scorer rebase | `crates/core/src/lib.rs:1196-1219` |
| Adaptive handoff adoption | `web/js/bridge.js:1020-1056`; `web/src/main.rs:5999-6018` |
| Retained ledger drain | `web/src/main.rs:5550-5600` |

### 3.6 Windows and matching

| Claim | Location |
|---|---|
| Perfect 20 / Good 60 / match 100 ms | `crates/core/src/lib.rs:840-842` |
| Matching window with tempo map | `crates/core/src/lib.rs:1789-1811` |
| Tempo-map elapsed conversion | `crates/core/src/lib.rs:1739-1787` |

## 4. Focused checks

### 4.1 Late-delivery contract

```sh
cargo test -p rudiment-core --locked late_delivery
```

```text
running 2 tests
test tests::v4_confirmed_miss_cannot_be_reopened_by_late_delivery ... ok
test tests::v4_retained_ledger_rejects_late_delivery_behind_its_watermark ... ok
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 151 filtered out

running 1 test
test tests::rejects_late_delivery_and_aborts_on_explicit_work_limit ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 14 filtered out
```

`v4_retained_ledger_rejects_late_delivery_behind_its_watermark`
(`crates/core/src/lib.rs:4658-4689`) advances the watermark to 3751.0 ms and
observes a 3750.9 ms event: `LateDelivery`, the note stays a single decision and
finishes as missed. This is deterministic software evidence of the contract.

### 4.2 Full core suite

```sh
cargo test -p rudiment-core --locked
```

`153 passed` (library), `15 passed` (examples), `6 passed` (remaining example
targets), 0 failed. This includes the timing-boundary, tempo-map, retime,
rebase, simultaneous-hit and dense-matching tests.

### 4.3 Calibration unit suite

```sh
cargo test -p rudiment-web --locked calibration
```

`13 passed, 0 failed`, including injected early (`-60`) and late (`+45`)
offsets, ordinal assignment, missed beats, extras, outlier rejection and the
minimum-valid-hit gate.

### 4.4 Playhead and clock regressions (existing tests, unmodified)

| Test | File | Result |
|---|---|---|
| buffered output and calibrated MIDI agree with the audible beat | `tests/e2e/performance-correctness.spec.ts:36` | passed |
| dense MIDI traffic and a delayed frame recover both views to the audio timeline | `tests/e2e/performance-correctness.spec.ts:162` | passed |
| the output-time correlation falls back to the context clock and recovers without a rewind | `tests/e2e/playhead-projection.spec.ts:117` | passed |
| past unplayed notes become missed while future notes stay neutral and the playhead interpolates continuously | `tests/e2e/rudiment.spec.ts:2371` | passed |

These cover delayed-frame recovery and correlation fallback/recovery. They do
not cover loop-wrap monotonicity or sustained contention, which remain
unverified (finding F6); frame pacing belongs to #348.

## 5. Derivations

### 5.1 Delivery rejection inequality (corrected)

Definitions at the audited source:

- `E`: MIDI event timestamp (performance ms), preserved from the browser event;
- `C`: saved calibration offset, **signed** (positive = player/device late);
- `T = min(origin + elapsed(beat), now)`: the musical-now term;
- `G = 32 ms`: delivery grace;
- active watermark `W = T - max(C, 0) - G` (`web/src/main.rs:5727-5732`);
  the retained boundary ledger uses `W = now - max(C, 0) - G`
  (`web/src/main.rs:5550-5556`);
- submitted calibrated event time `E - C` (`web/src/main.rs:6920`);
- rejection when `E - C + 0.000001 < W`
  (`crates/core/src/lib.rs:1127-1132`).

Substituting:

```text
E - C + ε < T - max(C, 0) - G
⇔ T - E > G + max(C, 0) - C - ε
```

Ignoring the floating-point epsilon:

```text
T - E > G + max(C, 0) - C
```

- `C ≥ 0`: threshold is `G` (32 ms).
- `C = 0`: threshold is `G`.
- `C < 0`: threshold is `G - C = G + |C|` (for example 77 ms at `C = -45`).

Equality is accepted because the rejection is strict (the `+ε` only shifts the
boundary by 1 µs). The previous revision of this appendix defined
`L = max(latency, 0)` and substituted it into both sides, concluding that
"calibration cancels". That is wrong: the event path uses the signed `C`, and
only the watermark clamps it. The measured matrix in §6.4 confirms the
asymmetry.

### 5.2 Effective delivery threshold relative to the audible clock

Let the scoring origin `O` be early relative to the audible transport origin by
`Δ = true_origin - O > 0`. At real time `t` (constant tempo, offset 0), the
musical-now term is `T = O + elapsed = t - Δ`. For an event stamped at its true
audible target `E` and delivered with backlog `D = t - E`, substitution into
§5.1 gives:

```text
D > G + max(C, 0) - C + Δ
```

So a cold-start origin error *raises* the delivery backlog the app tolerates,
partially masking F2, while a warm/correct origin gives the nominal threshold.
With `Δ ≈ 35 ms` measured cold and `Δ ≈ 0` warm, the threshold is ≈67 ms versus
32 ms. The real-app matrix in §6.3 matches exactly: a 64 ms backlog is accepted
cold and rejected warm.

### 5.3 Decision frontier and scoring tail

- Decision frontier per note: `target + 2 × match_ms` = target + 200 ms with the
  default 100 ms match window (`crates/core/src/lib.rs:1154`).
- Scoring tail constant: `2 × 100 + 32 + 2 = 234 ms`
  (`web/src/main.rs:548`), plus `max(latency, 0)` converted to beats at the
  final tempo (`web/src/main.rs:5496-5498`).

### 5.4 Matching-window examples

`match_ms = min(100, 0.4 × nearest_inter-onset) max 35`
(`crates/core/src/lib.rs:1808`):

| Tempo | Subdivision | Inter-onset | 0.4 × IOI | Effective match |
|---:|---|---:|---:|---:|
| 60 BPM | quarter | 1000 ms | 400 ms | 100 ms |
| 60 BPM | sixteenth | 250 ms | 100 ms | 100 ms |
| 80 BPM | sixteenth | 187.5 ms | 75 ms | 75 ms |
| 120 BPM | sixteenth | 125 ms | 50 ms | 50 ms |
| 180 BPM | sixteenth | 83.33 ms | 33.33 ms | 35 ms (floor) |
| 120 BPM | 32nd | 62.5 ms | 25 ms | 35 ms (floor) |

This helper is not the live attribution window: the `IncrementalScorer` is
constructed with the configured `match_ms` (100 ms default,
`web/src/main.rs:5663-5675`), so live practice accepts events up to 100 ms from
a target regardless of subdivision. The controlled baseline confirms that a
40 ms offset still matches at 180 BPM sixteenths (§6.8). The narrowed values
above apply where the helper is used (whole-session scoring API) and to the
separate adaptive precision context cap.

### 5.5 Presented jitter clamp in milliseconds

`0.05 beat` (`web/js/bridge.js:223`):

| Tempo | Clamp |
|---:|---:|
| 60 BPM | 50.0 ms |
| 80 BPM | 37.5 ms |
| 120 BPM | 25.0 ms |
| 180 BPM | 16.7 ms |

### 5.6 Look-ahead in beats

Tone's 100 ms look-ahead at 120 BPM is 0.2 beat; the 50 ms update interval is
0.1 beat. At 60 BPM they are 0.1 and 0.05 beat.

## 6. New measurements (this audit)

Commands, repeats and failures are in §2. Raw per-run records are the JSON
objects printed by the harnesses; the tables below retain every run's decisive
values.

### 6.1 Cold/warm scoring origin

`delta = beat-derived origin − stored first practice click`, and the impact
column is a correctly stamped snare hit dispatched at the true audible time of
the next note, read from the app's own notehead judgement.

| Warm | Count-in | delta (ms), 4 runs | impact judgement / error | 4 runs |
|---|---|---|---|---|
| no | off | +35.7, +32.9, +37.5, +38.2 | good / +36, good / +33, good / +38, good / +38 |
| no | one bar | +19.8, +31.0, +26.6, +40.3 | perfect / +20, good / +32, good / +27, good / +41 |
| yes | off | +0.01, +0.11, +0.15, +0.13 | perfect / 0 (all four) |
| yes | one bar | −0.08, +0.01, −0.07, −0.01 | perfect / 0 (all four) |

Summary: cold no count-in **+33.5 to +38.2 ms**; cold with count-in **+19.8 to
+40.3 ms**; warm **−0.08 to +0.15 ms**. Cold impact errors were **+20 to +41 ms** (one at the inclusive 20 ms Perfect boundary, the rest Good)
(one at the inclusive Perfect boundary of 20 ms, the rest Good); every warm
impact was Perfect at 0 ms. This is new independent evidence for the mechanism
previously reported by #366, with a smaller magnitude on this session.

### 6.2 Native correlation usability at cold start

Polled from the first metronome source start until `getOutputTimestamp()`
returned a non-zero `performanceTime`:

| Run | First sample | Usable after | Usable sample |
|---|---:|---:|---|
| 1 | `{contextTime: 0, performanceTime: 0}`, outputLatency 0 | 21.1 ms | performanceTime > 0, outputLatency 24 ms |
| 2 | same | 20.4 ms | same |
| 3 | same | 21.6 ms | same |
| 4 | same | 21.0 ms | same |

The correlation recovers quickly, but the scoring origin has already been
pinned from the fallback in that window.

### 6.3 Real-app late delivery (preserved timestamp)

An accurately stamped event at the first note's stored target, delivered after
the listed backlog. Two repetitions per cell, identical outcomes.

| Warm | Backlog 32 ms | 64 ms | 150 ms | 250 ms |
|---|---|---|---|---|
| no (cold origin) | accepted | **accepted** | scoring stopped | scoring stopped |
| yes | accepted | **scoring stopped** | scoring stopped | scoring stopped |

The 64 ms split is the §5.2 prediction: cold effective threshold ≈ 67 ms, warm
≈ 32 ms. The 32 ms case is accepted at the inclusive boundary. The 150 ms case
reproduces the #366 observation on this host.

### 6.4 Core delivery matrix with signed calibration

External harness `diag-delivery` (outside the repository) replicating the
production watermark expression and calling the real
`rudiment_core::IncrementalScorer`. Threshold is `G + max(C,0) − C`; "accepted"
at threshold 0 and +0.1 below/at it, rejected at +0.1 above it.

| C (ms) | Threshold (ms) | Rejected at | Accepted at |
|---:|---:|---:|---:|
| −100 | 132 | 132.1 | 131.9, 132.0 |
| −60 | 92 | 92.1 | 91.9, 92.0 |
| −45 | 77 | 77.1 | 76.9, 77.0 |
| −32 | 64 | 64.1 | 63.9, 64.0 |
| −20 | 52 | 52.1 | 51.9, 52.0 |
| −1 | 33 | 33.1 | 32.9, 33.0 |
| 0 | 32 | 32.1 | 31.9, 32.0 |
| +1 | 32 | 32.1 | 31.9, 32.0 |
| +20 | 32 | 32.1 | 31.9, 32.0 |
| +32 | 32 | 32.1 | 31.9, 32.0 |
| +45 | 32 | 32.1 | 31.9, 32.0 |
| +60 | 32 | 32.1 | 31.9, 32.0 |
| +100 | 32 | 32.1 | 31.9, 32.0 |

Representative backlog sweep (`C = −45`): 64 ms accepted, 77.0 ms accepted and
77.1 ms rejected at the measured boundary, 150 ms and 250 ms rejected. At
`C = 0` and `C = +45`, 32.0 ms is accepted and 32.1 ms rejected. Dense 125 ms and 250 ms spacings with
simultaneous snare+kick gave identical rejection for both instruments at the
same boundary. A genuine late strike (+90 ms) delivered within the grace was
matched as Late; an on-time event delivered 150 ms late was `LateDelivery`.

Callback-ordering race, same preserved event at 1000.0 ms and same watermark at
1032.0 ms (`C = 0`, 64 ms backlog):

| Order | Outcome |
|---|---|
| hit callback before the tick advances the watermark | matched |
| tick advances the watermark before the hit callback | `LateDelivery { event_ms: 1000.0, watermark_ms: 1032.0 }` |

The timestamp alone does not decide the outcome; the ordering does, which is
why a real-device backlog policy must be explicit about both.

### 6.5 Calibration absorption

Synthetic snare hits stamped at the true audible cue time plus a known injected
offset. `cue delta` is the median (true cue − cue time the app projected when it
scheduled the cue).

| Warm | Injected | Suggested offset, 4 runs | Median cue delta, 4 runs |
|---|---:|---|---|
| no | −40 | −30, −34, −33, −31 | +10.5, +5.9, +7.4, +8.7 |
| no | +40 | +48, +46, +48, +48 | +8.2, +5.8, +8.2, +8.2 |
| yes | −40 | −40, −40, −40, −40 | +0.08, +0.15, −0.03, +0.08 |
| yes | +40 | +40, +40, +40, +40 | −0.03, −0.02, −0.03, −0.02 |

Warm calibration recovers the injected offset exactly. Cold calibration adds
**+6 to +10.5 ms** (one earlier cold run: +12.4 ms) of clock-reference error to
the saved offset. It therefore measures the device/player offset *plus* part of
the internal cold-start inconsistency; it does not absorb the full origin error
because the cues are scheduled after audio setup has progressed. A saved cold
offset later applied to a warm run shifts hits early by that absorbed amount.

### 6.6 Tempo change versus pause/resume control

Four runs each, same exercise, hit dispatched at the true audible click time:

| Case | Post-resume error (ms), 4 runs | Judgement |
|---|---|---|
| Pause → Resume (control) | +1, +5, +1, +1 | perfect |
| Tempo 60 → 120, then Resume | +13, +14, +13, +14 | perfect |

The tempo retime adds roughly **+10 ms** relative to the pause/resume control,
not the order-of-magnitude divergence hypothesised in F3. All remain inside the
20 ms Perfect window. The origin is rebased on resume
(`web/src/main.rs:5655-5662`), which also corrects a cold-start origin error;
the control's +1 to +5 ms residual is the pause/resume alignment itself.

### 6.7 Representative raw records

One cold origin record, verbatim (the other runs have the same shape):

```json
CLOCK347 {"warm":false,"countIn":"0","deltaBeatDerived":35.72142851182389,
"immediate":{"now":1505.199999988079,"beat":0,
  "click":{"performanceTime":1561.6000000238419,"beat":0},"clicks":1,"captured":1},
"later":{"at":2207,"beat":0.6096785714643342,"origin":1597.3214285356657,
  "stamp":{"contextTime":0.711583560090703,"performanceTime":2202.899999976158},
  "outputLatency":0.024,"contextTime":0.7430385487528345},
"impact":{"beat":2,"stored":3597.033911588469,"projected":3597.0029229024954,
  "delta":-0.030988685973625252,"judgement":"good",
  "label":"good +36 milliseconds","errorMs":36}}
```

One cold calibration record, abbreviated after the first and last cue rows
(`storedCue` is the projection made when the cue was scheduled, `trueCue` the
current-correlation projection, `suggested` the app's saved estimate):

```json
CAL347 {"warm":false,"injected":-40,"suggested":"-30 ms","cues":{"records":[
 {"index":0,"storedCue":4080.199999988079,"trueCue":4090.904988626369,"delta":10.704988638289706},
 {"index":11,"storedCue":12330.5,"trueCue":12340.904988626367,"delta":10.404988626367413}],
 "stamp":{"contextTime":0,"performanceTime":512.1999999880791},
 "contextTime":0.017414965986394557,"outputLatency":0.024}}
```

Core delivery records:

```text
RACE order=hit_before_tick event=1000.0 watermark=1032.0 outcome=matched=1 missed=0
RACE order=tick_before_hit event=1000.0 watermark=1032.0 outcome=LateDelivery { event_ms: 1000.0, watermark_ms: 1032.0 }
BOUNDARY c=-45.0 delay=77.0 threshold=77.0 rejected=false outcome=matched=1 missed=0
BOUNDARY c=-45.0 delay=77.1 threshold=77.0 rejected=true outcome=LateDelivery { event_ms: 1045.0, watermark_ms: 1045.1 }
```

### 6.8 Controlled-hits baseline (BPM/subdivision/offset/jitter/drift)

External harness `diag-baseline` (outside the repository) driving the real
`IncrementalScorer` with `ScoringConfig::default()`. Each condition generates
300 expected snare hits on a uniform grid (the simultaneous condition adds a
kick every fourth hit), stamps each hit at its target plus the scenario error,
and advances the watermark 40 ms behind the event before observing it, so
delivery backlog is not the variable under test. Errors are read back from the
authoritative `HitResult::error_ms`.

| Condition | BPM | Subdivision | Spacing |
|---|---:|---|---:|
| `60_quarter` | 60 | quarter | 1000 ms |
| `60_sixteenth` | 60 | sixteenth | 250 ms |
| `90_triplet` | 90 | eighth triplet | 222.2 ms |
| `120_eighth` | 120 | eighth | 250 ms |
| `120_sixteenth` | 120 | sixteenth | 125 ms |
| `120_sixteenth_simultaneous` | 120 | sixteenth + kick every 4th | 125 ms |
| `180_sixteenth` | 180 | sixteenth | 83.3 ms |

Scenarios: no error; constant offsets −40, −25, −10, +10, +25, +40 ms;
uniform jitter ±15, ±30, ±45 ms from a fixed-seed LCG; linear drift ±2 ms/min;
and 5% outliers at +80 ms. Metrics per run: sample count, signed mean/median,
absolute median/p95/p99/max, least-squares recovered drift (ms/min), judgement
counts and missed/extras/rejections.

| Condition | Scenario | n | signed median | abs median | p95 | p99 | max | drift ms/min | P/G/E/L | missed | extras |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|---:|---:|
| 60_quarter | none | 300 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.00 | 300/0/0/0 | 0 | 0 |
| 60_quarter | jitter ±15 | 300 | −0.3 | 7.4 | 14.3 | 14.7 | 15.0 | 0.07 | 300/0/0/0 | 0 | 0 |
| 60_quarter | jitter ±30 | 300 | −0.5 | 14.7 | 28.7 | 29.5 | 30.0 | 0.13 | 206/94/0/0 | 0 | 0 |
| 60_quarter | jitter ±45 | 300 | −0.8 | 22.1 | 43.0 | 44.2 | 45.0 | 0.20 | 133/167/0/0 | 0 | 0 |
| 60_quarter | drift +2 | 300 | 5.0 | 5.0 | 9.5 | 9.9 | 10.0 | 2.00 | 300/0/0/0 | 0 | 0 |
| 60_quarter | outliers +80 | 300 | 0.0 | 0.0 | 0.0 | 80.0 | 80.0 | −0.00 | 286/0/0/14 | 0 | 0 |
| 60_sixteenth | none | 300 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.00 | 300/0/0/0 | 0 | 0 |
| 60_sixteenth | jitter ±30 | 300 | −0.5 | 14.7 | 28.7 | 29.5 | 30.0 | 0.53 | 206/94/0/0 | 0 | 0 |
| 60_sixteenth | drift +2 | 300 | 1.2 | 1.2 | 2.4 | 2.5 | 2.5 | 2.00 | 300/0/0/0 | 0 | 0 |
| 60_sixteenth | outliers +80 | 300 | 0.0 | 0.0 | 0.0 | 80.0 | 80.0 | −0.02 | 286/0/0/14 | 0 | 0 |
| 90_triplet | none | 300 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.00 | 300/0/0/0 | 0 | 0 |
| 90_triplet | jitter ±30 | 300 | −0.5 | 14.7 | 28.7 | 29.5 | 30.0 | 0.60 | 206/94/0/0 | 0 | 0 |
| 90_triplet | drift +2 | 300 | 1.1 | 1.1 | 2.1 | 2.2 | 2.2 | 2.00 | 300/0/0/0 | 0 | 0 |
| 90_triplet | outliers +80 | 300 | 0.0 | 0.0 | 0.0 | 80.0 | 80.0 | −0.02 | 286/0/0/14 | 0 | 0 |
| 120_eighth | none | 300 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.00 | 300/0/0/0 | 0 | 0 |
| 120_eighth | jitter ±30 | 300 | −0.5 | 14.7 | 28.7 | 29.5 | 30.0 | 0.53 | 206/94/0/0 | 0 | 0 |
| 120_eighth | drift +2 | 300 | 1.2 | 1.2 | 2.4 | 2.5 | 2.5 | 2.00 | 300/0/0/0 | 0 | 0 |
| 120_eighth | outliers +80 | 300 | 0.0 | 0.0 | 0.0 | 80.0 | 80.0 | −0.02 | 286/0/0/14 | 0 | 0 |
| 120_sixteenth | none | 300 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.00 | 300/0/0/0 | 0 | 0 |
| 120_sixteenth | jitter ±30 | 300 | −0.5 | 14.7 | 28.7 | 29.5 | 30.0 | 1.06 | 206/94/0/0 | 0 | 0 |
| 120_sixteenth | drift +2 | 300 | 0.6 | 0.6 | 1.2 | 1.2 | 1.2 | 2.00 | 300/0/0/0 | 0 | 0 |
| 120_sixteenth | outliers +80 | 299 | 0.0 | 0.0 | 0.0 | 80.0 | 80.0 | −4.19 | 286/1/0/12 | 1 | 1 |
| 120_sixteenth_simultaneous | none | 375 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.00 | 375/0/0/0 | 0 | 0 |
| 120_sixteenth_simultaneous | jitter ±30 | 375 | −0.3 | 15.2 | 28.7 | 29.5 | 30.0 | −1.06 | 255/120/0/0 | 0 | 0 |
| 120_sixteenth_simultaneous | drift +2 | 375 | 0.6 | 0.6 | 1.2 | 1.2 | 1.2 | 2.00 | 375/0/0/0 | 0 | 0 |
| 120_sixteenth_simultaneous | outliers +80 | 374 | 0.0 | 0.0 | 0.0 | 80.0 | 80.0 | −4.00 | 359/1/0/14 | 1 | 1 |
| 180_sixteenth | none | 300 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | −0.00 | 300/0/0/0 | 0 | 0 |
| 180_sixteenth | jitter ±30 | 300 | −0.5 | 14.7 | 28.7 | 29.5 | 30.0 | 1.59 | 206/94/0/0 | 0 | 0 |
| 180_sixteenth | drift +2 | 300 | 0.4 | 0.4 | 0.8 | 0.8 | 0.8 | 2.00 | 300/0/0/0 | 0 | 0 |
| 180_sixteenth | outliers +80 | 300 | 0.0 | 0.0 | 0.0 | 80.0 | 80.0 | −0.05 | 286/0/0/14 | 0 | 0 |

Full matrix: 91 rows (7 conditions × 13 scenarios) retained in the run output;
the rows above are the non-redundant ones. Observations:

- **Zero error is exact:** every `none` run reports 0.0 for median, p95, p99 and
  max. The scoring arithmetic introduces no measurable error of its own.
- **Constant offsets are recovered exactly:** ±10, ±25 and ±40 ms produce a
  signed median equal to the injected value at every condition, with
  `abs p95 = |offset|`, no misses, extras or rejections. ±10 stays Perfect; ±25
  and ±40 are Good. A 40 ms offset matches even at 180 BPM sixteenths, because
  the live `IncrementalScorer` uses the configured 100 ms window
  (`web/src/main.rs:5663-5675`), not the tempo-narrowed helper in §5.4.
- **Jitter:** the same fixed-seed sequence is reused per condition, so the error
  distributions are identical; only the spurious time-regression slope changes
  with spacing. ±15 ms: all Perfect, p95 14.3, max 15.0. ±30 ms: 206 Perfect /
  94 Good, p95 28.7, max 30.0. ±45 ms: 133 Perfect / 167 Good, p95 43.0, max
  45.0. No misses or extras. The non-zero drift column for jitter is regression
  noise on a random sequence, not real drift.
- **Drift is recovered exactly:** +2 and −2 ms/min report ±2.00 in every
  condition. The absolute cumulative error at 300 hits depends on the session
  duration: 10 ms at 60 BPM quarters, 0.8 ms at 180 BPM sixteenths. Absolute
  p95 is therefore not comparable across tempos; the rate is.
- **Outliers:** 5% of hits at +80 ms are classified Late (14 per run) at most
  conditions. At 120 BPM sixteenths and in the simultaneous condition, one hit
  is missed and one counted as an extra, and the mean/slope are visibly
  distorted (−4.19 / −4.00 ms/min). Use median/robust metrics near dense grids.
- **Simultaneous snare+kick:** all 375 expected events matched in the nominal,
  jitter and drift scenarios; no cross-instrument misrouting was observed.

Decisive harness logic:

```rust
let spacing_ms = 60_000.0 / bpm * subdivision;
let intended = ORIGIN_MS + index as f64 * spacing_ms;
let elapsed_min = (index as f64 * spacing_ms) / 60_000.0;
let error = match scenario {
    Scenario::None => 0.0,
    Scenario::Offset(value) => value,
    Scenario::Jitter(half_width) => rng.uniform(half_width),
    Scenario::Drift(rate) => rate * elapsed_min,
    Scenario::Outliers(amplitude) => if rng.next() < 0.05 { amplitude } else { 0.0 },
};
scorer.advance_event_time(intended + error - 40.0).unwrap();
scorer.observe(observed(intended + error, instrument), intended + error);

// Per-run metrics from summary.results:
// signed mean/median, |error| median/p95/p99/max, least-squares slope of
// error against expected timestamp (×60_000 for ms/min), judgement counts,
// and summary missed/extras/wrong_instrument.
```

The LCG is `state = state * 6364136223846793005 + 1442695040888963407`
(seed `0x347123456789abc`), taking bits 11–63 as a uniform f64.
Main-thread load and background/foreground transitions are not represented by
this core harness; lifecycle transitions were measured separately in §6.1 and
§6.6, a short browser load comparison is in §6.9, and sustained load remains
#348's scope.

### 6.9 Main-thread load (short browser comparison)

Warm audio context, dense sixteenth exercise, preserved event timestamps
stamped at each beat's current-correlation audible time. Load is a 20 ms busy
loop every 40 ms (≈50% main-thread occupancy) installed after playback started.
Six beats per run, three runs per mode.

| Mode | Dispatch lateness (ms) | Judgement | Error (ms) | Scoring stopped |
|---|---|---|---|---|
| Control | 0.2–1.9 (all runs) | Perfect, 18/18 | 0 | No |
| Loaded | 15.8–18.8 (all runs) | Perfect, 18/18 | 0 | No |

Moderate main-thread contention delays the callback but not the preserved event time;
delivery stayed inside the 32 ms grace, so scoring was unaffected. This is not a
claim about severe or sustained load: injected backlogs of 64/150/250 ms are in
§6.3, and long-session load is #348's scope.

Load injection (installed after playback started):

```js
setInterval(() => {
  const end = performance.now() + 20;
  while (performance.now() < end) { /* controlled occupancy */ }
}, 40);
```

Each hit is stamped with the beat's current-correlation audible time (the
`dispatchAtAudibleTime` logic in §8.1) and `receipt - projected` is recorded as
dispatch lateness.

## 7. Inherited prior measurements (not re-executed)

Quoted from the cited reports so the conclusions can be reviewed without the
original archives. Different sessions/hosts from §6; they are prior evidence,
not measurements of this audit.

### 7.1 Cold vs warm origin discrepancy (#366)

`later native projection − stored first click`, and the beat-derived origin
variant, in milliseconds:

| Sample | Cold: native − stored | Cold: beat-derived − stored | Warm: native − stored | Warm: beat-derived − stored |
|---:|---:|---:|---:|---:|
| 1 | +58.976 | +59.176 | −0.030 | +0.070 |
| 2 | +61.366 | +61.666 | −0.026 | +0.174 |
| 3 | +59.657 | +59.857 | −0.021 | +0.179 |
| 4 | +58.569 | +58.769 | +0.019 | +0.219 |

Same conclusion, larger magnitude than §6.1: the discrepancy is session- and
host-dependent and must not be turned into a universal constant.

### 7.2 Preserved event time, delayed delivery (#366)

Three diagnostics stamped an event at its scheduled target and delivered it
150.4–151.7 ms later. All three showed
`Scoring stopped to preserve reliable results`. Correction: the committed
generator for this scenario **is** retained in
`docs/timing-sensitive-browser-test-independent-validation-evidence.md`
(§ Reproduction generators, `rudiment-independent-generate.py`, the
`preserved timestamp delivered after the frontier` case). The earlier #347
revision wrongly said the generators were not committed.

### 7.3 Unchanged target-test matrix (#366)

Each cell is passed/attempted, four repetitions, zero retries:

| Revision | Workers | Adaptive test | Playhead test | Combined seconds |
|---|---:|---:|---:|---:|
| A (`cec45ff…`) | 1 | 4/4 | 4/4 | 66.38 |
| A | 2 | 4/4 | 4/4 | 35.15 |
| A | 4 | 4/4 | 4/4 | 22.76 |
| M (`9b2ab04…`) | 1 | 4/4 | 4/4 | 66.24 |
| M | 2 | 4/4 | 4/4 | 34.77 |
| M | 4 | 4/4 | 4/4 | 22.32 |

The historical CI playhead failure was 49.9 ms p95 with **two** workers, so
local four-worker passes do not establish a portable worker cap.

### 7.4 Minimal workload (#366)

Four workers, four repetitions, 180 rAF intervals per page; CDP duration deltas
in milliseconds:

| Condition | Task | Script | Layout | Style | rAF median / p95 / max |
|---|---:|---:|---:|---:|---|
| Blank page | 32.106 | 4.447 | 0 | 0 | 16.7 / 16.7–16.8 / 16.8 |
| Loaded static | 48.510 | 5.903 | 0.463 | 0.491 | 16.7 / 16.7–16.8 / 16.8 |
| Playing | 103.750 | 29.325 | 0.478 | 11.367 | 16.7 / 16.7–16.8 / 16.8 |
| Playing, state tick off | 88.767 | 19.599 | 0.458 | 8.505 | 16.7 / 16.7–16.8 / 16.8 |

CDP metrics omit compositor/display and physical audio.

## 8. Reproduction

### 8.1 Retained generators

`docs/timing-sensitive-browser-test-independent-validation-evidence.md`
§ Reproduction generators retains:

- `rudiment-independent-clock.py` — the minimal origin cold/warm diagnostic
  used for F1;
- `rudiment-independent-generate.py` — includes the preserved-timestamp
  late-delivery scenario used for F2;
- `rudiment-independent-load.py` — the workload diagnostic.

They are pinned to their measured revisions in that appendix. This audit wrote
its own temporary specs under `tests/e2e/_diag347-*.spec.ts` with a temporary
`_diag347.config.ts` (`testIgnore: []`, first project only), then removed them
before committing. The setup helpers (`denseBarsMidi`, `installMidiInput`,
`importMidi`, count-in configuration) were copied verbatim from the tracked
`tests/e2e/adaptive-handoff-dense.spec.ts`; the measurement core is:

```ts
// Workspace clock capture: every metronome source start, in click-log order.
AudioBufferSourceNode.prototype.start = function (...args) {
  if (w.rudiment?.identifyMetronomeBuffer(this.buffer)) {
    const c = this.context;
    w.__minimal.push({ at: performance.now(), audioTarget: args[0],
      contextTime: c.currentTime, outputLatency: c.outputLatency,
      stamp: c.getOutputTimestamp() });
  }
  return original.apply(this, args);
};

// Controlled on-time hit: project the stored click's audio target with the
// CURRENT correlation, dispatch a synthetic MIDI event stamped at that time,
// and read the app's own judgement label.
const index = clickSchedule.findIndex((c) => c.beat === targetBeat);
const source = __minimal[__minimal.length - clickSchedule.length + index];
const projected = stamp.performanceTime
  + (source.audioTarget - stamp.contextTime) * 1000;
__denseInput.dispatch([0x99, 38, 100], projected);
```

```ts
// Calibration absorption: stamp each cue hit at the true audible cue time
// plus an injected offset, then read .cal-suggested.
const trueCue = stamp.performanceTime
  + (entry.audioTarget - stamp.contextTime) * 1000;
__denseInput.dispatch([0x99, 38, 100], trueCue + injected);
```

### 8.2 Exact commands

```sh
# Deterministic contract
cargo test -p rudiment-core --locked late_delivery
cargo test -p rudiment-core --locked
cargo test -p rudiment-web --locked calibration

# Browser diagnostics (temporary spec/config, removed before commit)
npx playwright test -c tests/e2e/_diag347.config.ts -g "diag347 origin" --workers=1 --repeat-each=4 --retries=0
npx playwright test -c tests/e2e/_diag347.config.ts -g "diag347 delivery" --workers=1 --repeat-each=2 --retries=0
npx playwright test -c tests/e2e/_diag347.config.ts -g "diag347 calibration (cold|warm)" --workers=1 --repeat-each=4 --retries=0
npx playwright test -c tests/e2e/_diag347.config.ts -g "diag347 pause" --workers=1 --repeat-each=4 --retries=0
npx playwright test -c tests/e2e/_diag347.config.ts -g "diag347 tempo" --workers=1 --repeat-each=4 --retries=0

# Existing playhead/clock regressions
npx playwright test tests/e2e/performance-correctness.spec.ts tests/e2e/playhead-projection.spec.ts tests/e2e/rudiment.spec.ts \
  -g "buffered output and calibrated|dense MIDI traffic and a delayed frame|output-time correlation falls back|past unplayed notes" \
  --workers=2 --retries=0
```

## 9. What was not run, and why

- **No physical MIDI, audio loopback, speaker/ear, display-camera or acoustic
  measurement.** No hardware was available. Synthetic Web MIDI and headless
  audio are software paths only.
- **No iPad/Safari run.** No device. The iPad timestamp-domain question stays
  unverified.
- **No 60-minute soak, heap profiling or memory-leak audit.** Owned by #348.
  #348's soak was running for part of this audit; no browser diagnostics were
  run concurrently. They started only after it completed.
- **No full browser suite and no performance suite.** Four targeted playhead
  regressions were run; frame pacing is #348's scope.
- **No loop-wrap/contention stress beyond the existing regressions.** F6 stays
  unverified.
- **No production fix, threshold change, dependency change or workflow change.**
  Investigation only.

## 10. Data provenance and limits

- §4.1–§4.3 and §6 are new output from this audit; §5 is new arithmetic derived
  from source at the audited revision; §7 is inherited from #366 and #75 with
  attribution.
- The cold/warm comparison is an internal software comparison. It does not
  measure audible onset, and it cannot establish a universal correction. The
  measured magnitude differs from #366 (33–38 ms vs 58.6–61.4 ms) on a similar
  M4/Chrome environment, which is itself evidence against a fixed constant.
- The delivery contract is software behaviour. Real-device incidence of a
  delayed on-time event is unknown.
- Calibration absorption was measured with synthetic cues and hits; a physical
  pad, driver and audio route can add their own offsets.
- All conclusions about physical latency, iPad timestamp domains and display
  presentation remain unverified until the protocols in §12 of the main report
  are executed.
