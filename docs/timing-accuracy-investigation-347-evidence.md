# Timing accuracy investigation (issue 347) — reproducible evidence

Companion to [timing-accuracy-investigation-347.md](timing-accuracy-investigation-347.md).
This appendix records the audited revision, the source index behind every
claim, the arithmetic derivations, the one focused check executed in this
audit, and the prior measurements that are cited rather than re-executed.

## 1. Audit identity

| Field | Value |
|---|---|
| Issue | r0w4n/Rudiment #347 |
| Audited SHA | `eb570767ce56cd3fff2426cbafa7c12f5bf23523` |
| Commit date | 2026-12-13 |
| Environment | Linux x64 central CI runner |
| Browser / audio / MIDI hardware | None available in this audit |
| New measurements | Source audit, static derivation, one focused Rust check |
| Retained prior measurements | #366 (Apple M4, Chrome 158), #75 (Linux headless Chromium 158) |
| Production code changed | None |

Numeric values retained from prior reports are rounded as those reports
presented them. They are internal software measurements, not physical latency.

## 2. Execution ledger

| Order | Command | Result |
|---:|---|---|
| 1 | `git log -1 --format='%H %ci %s'` | Confirmed the audited SHA above |
| 2 | `git status --short` | Clean snapshot |
| 3 | Source reads / `grep` over `web/js/bridge.js`, `web/src/main.rs`, `crates/core/src/lib.rs`, `docs/` | Source index in §3 |
| 4 | `cargo test -p rudiment-core --locked late_delivery` | **3 passed, 0 failed** (§4) |
| 5 | No browser build, Playwright, performance or physical-device run | Not attempted; no build/hardware in this audit |

The focused command was run in the foreground with its real exit status (0).
No command was backgrounded and no failure was hidden behind a pipeline.

## 3. Source index at the audited SHA

All paths are repository-relative; line numbers refer to
`eb570767ce56cd3fff2426cbafa7c12f5bf23523`.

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
| Watermark computation and advance | `web/src/main.rs:5727-5745` |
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
| Calibration applied by subtraction | `web/src/main.rs:6920` |
| Hit submission to active/retained scorer | `web/src/main.rs:6978-6983` |
| Count-in scorable guard | `web/src/main.rs:2783-2785`, `6945-6968` |
| Calibration cue scheduling and projection | `web/js/bridge.js:1382-1403` |
| Latency persisted with MIDI profile | `web/src/main.rs:7403` |
| Latency loaded from settings | `web/src/main.rs:7736-7740` |

### 3.5 Lifecycle

| Claim | Location |
|---|---|
| Pause, resume marker and position settling | `web/src/main.rs:6251-6316` |
| Resume launch | `web/src/main.rs:6317-6337` |
| Reset | `web/src/main.rs:6368-6396` |
| Stop / navigation | `web/src/main.rs:6402-6429` |
| Tempo change / retime | `web/src/main.rs:6471-6507` |
| Retime map construction | `web/src/main.rs:2626-2662` |
| Scorer retime | `crates/core/src/lib.rs:1168-1194` |
| Scorer rebase | `crates/core/src/lib.rs:1196-1219` |
| Adaptive handoff adoption | `web/js/bridge.js:1020-1056`; `web/src/main.rs:5999-6018` |
| Retained ledger drain | `web/src/main.rs:5550-5600` |

### 3.6 Windows and matching

| Claim | Location |
|---|---|
| Perfect 20 / Good 60 / match 100 ms | `crates/core/src/lib.rs:840-842` |
| Matching window with tempo map | `crates/core/src/lib.rs:1789-1811` |
| Tempo-map elapsed conversion | `crates/core/src/lib.rs:1739-1787` |

## 4. Focused check: late-delivery contract

Command:

```sh
cargo test -p rudiment-core --locked late_delivery
```

Observed result:

```text
running 2 tests
test tests::v4_confirmed_miss_cannot_be_reopened_by_late_delivery ... ok
test tests::v4_retained_ledger_rejects_late_delivery_behind_its_watermark ... ok
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 151 filtered out

running 1 test
test tests::rejects_late_delivery_and_aborts_on_explicit_work_limit ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 14 filtered out
```

The decisive retained test (`crates/core/src/lib.rs:4658-4689`) does this:

1. Creates 16 expected snare notes at 250 ms spacing.
2. Scores the first 15 exactly on their targets.
3. Advances the watermark to 3740.0 ms: a 3740.0 ms hit is still
   attributable (inclusive boundary).
4. Advances the watermark to 3751.0 ms: a 3750.9 ms hit is no longer
   attributable and `observe` returns `LateDelivery`.
5. Finishes with `matched = 15`, `missed = 1`; the late event neither reopens
   nor double-counts the note.

This is deterministic software evidence of the contract, not a browser or
hardware measurement.

## 5. Derivations

### 5.1 Delivery rejection inequality

Definitions at the audited SHA:

- event timestamp `E` (performance ms);
- `T = min(origin + elapsed(beat), now)`, the musical-now term;
- calibration `L = max(latency_ms, 0)`;
- grace `G = 32 ms`;
- watermark `W = min(origin + elapsed(beat), now) - L - G`
  (`web/src/main.rs:5727-5732`);
- submitted calibrated time `E - L` (`web/src/main.rs:6920`);
- rejection when `E - L + 0.000001 < W`
  (`crates/core/src/lib.rs:1127-1132`).

Substituting `T`:

```
E - L < T - L - G
⇔ E < T - G
⇔ T - E > G = 32 ms
```

Calibration cancels. The note's match window and decision frontier do not
enter this test. Ordering between the input callback and the deferred state
tick decides whether a given delivery is observed before or after the
watermark advances.

### 5.2 Decision frontier and scoring tail

- Decision frontier per note: `target + 2 × match_ms` = target + 200 ms with the
  default 100 ms match window (`crates/core/src/lib.rs:1154`).
- Scoring tail constant: `2 × 100 + 32 + 2 = 234 ms`
  (`web/src/main.rs:548`), plus `max(latency, 0)` converted to beats at the
  final tempo (`web/src/main.rs:5496-5498`).

### 5.3 Matching-window examples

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

### 5.4 Presented jitter clamp in milliseconds

`0.05 beat` (`web/js/bridge.js:223`):

| Tempo | Clamp |
|---:|---:|
| 60 BPM | 50.0 ms |
| 80 BPM | 37.5 ms |
| 120 BPM | 25.0 ms |
| 180 BPM | 16.7 ms |

### 5.5 Look-ahead in beats

Tone's 100 ms look-ahead at 120 BPM is 0.2 beat; the 50 ms update interval is
0.1 beat. At 60 BPM they are 0.1 and 0.05 beat.

## 6. Retained prior measurements (not re-executed)

These tables are quoted from the cited reports so the conclusions can be
reviewed without the original local archives. They were measured on different
hosts (Apple M4 / Chrome 158 for #366; Linux headless Chromium 158 for #75) and
are not measurements of this audit's environment.

### 6.1 Cold vs warm origin discrepancy (#366)

`later native projection − stored first click`, and the beat-derived origin
variant, in milliseconds:

| Sample | Cold: native − stored | Cold: beat-derived − stored | Warm: native − stored | Warm: beat-derived − stored |
|---:|---:|---:|---:|---:|
| 1 | +58.976 | +59.176 | -0.030 | +0.070 |
| 2 | +61.366 | +61.666 | -0.026 | +0.174 |
| 3 | +59.657 | +59.857 | -0.021 | +0.179 |
| 4 | +58.569 | +58.769 | +0.019 | +0.219 |

At cold first source start the native pair was `{contextTime: 0,
performanceTime: 0}` and output latency was zero; later the pair was usable
with 24 ms output latency. Warm starts already had a usable pair and 24 ms
output latency. The 0.1–0.3 ms difference between the two origin methods
includes non-atomic sequential reads.

### 6.2 Preserved event time, delayed delivery (#366)

Three diagnostics stamped an event at its scheduled target and delivered it
150.4–151.7 ms later. All three showed the production message
`Scoring stopped to preserve reliable results`. A passing diagnostic here means
the undesirable limit was successfully observed, not that the input was
accepted. Nominal grace is 32 ms (§5.1).

### 6.3 Unchanged target-test matrix (#366)

Each cell is passed/attempted, four repetitions, zero retries:

| Revision | Workers | Adaptive test | Playhead test | Combined seconds |
|---|---:|---:|---:|---:|
| A (`cec45ff…`) | 1 | 4/4 | 4/4 | 66.38 |
| A | 2 | 4/4 | 4/4 | 35.15 |
| A | 4 | 4/4 | 4/4 | 22.76 |
| M (`9b2ab04…`) | 1 | 4/4 | 4/4 | 66.24 |
| M | 2 | 4/4 | 4/4 | 34.77 |
| M | 4 | 4/4 | 4/4 | 22.32 |

48/48 passed on that host. The historical CI playhead failure was 49.9 ms p95
with **two** workers; local four-worker passes do not establish a portable
worker cap. Across the primary investigation and publication recheck #366
reports 147 browser instances: 134 passed and 13 failed (nine deliberate
stress/PR299 assertions and four invalid initial cold-clock attempts).

### 6.4 Minimal workload (#366)

Four workers, four repetitions, 180 rAF intervals per page; CDP duration
deltas in milliseconds:

| Condition | Task | Script | Layout | Style | rAF median / p95 / max |
|---|---:|---:|---:|---:|---|
| Blank page | 32.106 | 4.447 | 0 | 0 | 16.7 / 16.7–16.8 / 16.8 |
| Loaded static | 48.510 | 5.903 | 0.463 | 0.491 | 16.7 / 16.7–16.8 / 16.8 |
| Playing | 103.750 | 29.325 | 0.478 | 11.367 | 16.7 / 16.7–16.8 / 16.8 |
| Playing, state tick off | 88.767 | 19.599 | 0.458 | 8.505 | 16.7 / 16.7–16.8 / 16.8 |

The state-off control is a diagnostic only and never saves results. CDP
metrics omit compositor/display and physical audio.

## 7. Reproduction queries

From the repository root at the audited SHA:

```sh
git rev-parse HEAD
grep -n "outputTime(now)\|perfAt(audioTime)" web/js/bridge.js
grep -n "runPerformance=this.perfAt" web/js/bridge.js
grep -n "session_start_ms_at_beat\|SCORING_DELIVERY_GRACE_MS" web/src/main.rs
grep -n "watermark\|advance_event_time" web/src/main.rs crates/core/src/lib.rs
grep -n "calibrated_ms = timestamp" web/src/main.rs
grep -n "DEFAULT_PERFECT_MS\|DEFAULT_GOOD_MS\|DEFAULT_MATCH_MS" crates/core/src/lib.rs
cargo test -p rudiment-core --locked late_delivery
```

## 8. What was not run, and why

- **No browser/Playwright run.** No `dist/` build existed in this checkout and
  a full Trunk release build plus a diagnostic spec was outside the focused
  scope of a documentation-only investigation. This is reported as not run,
  never as passed.
- **No `qa:performance`, `perf:fast`, `perf:full` or `perf:endurance`.** No
  production architecture change was made; physical performance claims are not
  made.
- **No physical MIDI, audio loopback, iPad/Safari, display-camera or acoustic
  measurement.** No hardware was available.
- **No long-session soak.** Owned by #348.

## 9. Data provenance and limits

- §4 is new output from this audit.
- §5 is new arithmetic derived from source at the audited SHA.
- §6 is retained from #366 and #75, with attribution; it was not re-measured.
- The cold/warm table is an internal clock comparison. It does not measure
  audible onset, and it cannot establish a universal 60 ms correction.
- The delivery contract is software behaviour. Real-device incidence of a
  delayed on-time event is unknown.
- All conclusions about physical latency, iPad timestamp domains and display
  presentation remain unverified until the protocols in §12 of the main report
  are executed.
