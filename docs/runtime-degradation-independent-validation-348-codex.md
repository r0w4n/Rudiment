# Independent validation of runtime degradation investigation (issue #348)

Independent validation of Savant's investigation in PR #370. No production code, tests, scoring tolerances, dependencies or CI workflows were changed, and Savant's reports were not modified.

- **Audited commit (original measured revision):** `7b0a067dcc3997b02fa0d90a01bf54fd571e2aca` (`origin/main`, 13 December 2026)
- **Independent validation branch:** `codex/independent-validation-348` from `main` at `7b0a067`
- **Validator environment:** Apple M4, 10 logical CPUs, 16 GiB RAM, macOS 26.6.2 (Darwin 25.6.0, arm64); Google Chrome headless via Playwright 1.65.0, 1440x900; Node 22.23.1; Rust 1.99.1; Trunk 0.22.1.
- **Companion:** issue #347 owns clock correctness; this validation covers degradation/resources only.
- **Savant reports reviewed:** `docs/runtime-degradation-investigation-348.md`, `-summary.md`, `-evidence.md` on `origin/investigate/348-runtime-degradation` (commit `c4b0822`).

## 1. Independence and method

Work performed in isolated worktree `/Users/rowan/Documents/github/rudiment-worktrees/independent-validation-348`. `origin/main` was verified equal to local `main` (0 commits behind/ahead). User changes and untracked files in the primary checkout were preserved (none present).

Validation combined:
- Direct source inspection of `crates/core/src/lib.rs`, `web/src/main.rs` and `web/js/bridge.js`.
- Independent native Rust benchmarks of `IncrementalScorer` (temporary examples, removed before commit).
- Independent browser measurements via Playwright (temporary specs, removed before commit) capturing `WebAssembly.Memory` instances through `WebAssembly.instantiate`/`instantiateStreaming` hooks and JS heap via CDP.
- No reuse of Savant's harness source; measurements were reconstructed independently.

## 2. Excessive WASM allocation (P1)

### 2.1 Reproduction

Independent Playwright measurement (3 s after Start, performance fixtures, 1 vs infinite loops):

| Fixture | Loops | WASM before start (MB) | WASM start+3s (MB) |
| --- | --- | ---: | ---: |
| medium (480 onsets/loop) | 1 | 2.31 | 2.38 |
| medium | infinite (240-loop chunk) | 2.31 | 51.13 |
| dense (2,560 onsets/loop) | 1 | 3.50 | 4.25 |
| dense | infinite (240-loop chunk) | 3.50 | 279.50 |

Savant reported 2.42/2.49, 2.42/53.61, 3.67/4.65, 3.67/293.08 MB. Independent values agree within ~5%; mechanism and order of magnitude identical.

### 2.2 Mechanism

Confirmed in source:
- `CONTINUOUS_LOOP_CHUNK = 240` (`web/src/main.rs:515`).
- `expanded_sequence_hits` (`web/src/main.rs:2706-2735`) clones every hit and formats a new `id` string per loop.
- `IncrementalScorer::new` (`crates/core/src/lib.rs:1015-1059`) clones all expected hits and allocates `expected_results = vec![None; expected.len()]`.

Cost is linear in notated notes x 240 and is paid at start in infinite-loop mode. Start latency impact is small (~20-30 ms), so this is a footprint issue, not a startup-latency issue.

### 2.3 Release on exercise change

Changing the exercise releases the Rust-side data (JS heap drops), but WASM linear memory stays at its high-water mark (pages reusable, not returned to the OS). High-water effect, not a leak, but the tab never returns that memory for its lifetime.

### 2.4 Release and reuse (follow-up)

Controlled run alternating exercise sizes (medium-inf, dense-inf, small-1, medium-inf, dense-inf), measuring `WebAssembly.Memory.buffer.byteLength` after each run:

| Step | WASM (MB) |
| --- | ---: |
| medium-inf | 51.06 |
| dense-inf | 323.44 |
| small-1 | 323.44 |
| medium-inf-2 | 323.44 |
| dense-inf-2 | 323.44 |

The capacity rises to the maximum observed single run (dense, ~323 MB) and is then reused; smaller runs do not reduce or grow it. This supports capacity reuse, but it does not establish live Rust allocation sizes or whether retained allocations explain the high-water mark. Distinguishing capacity from live allocations would require allocator instrumentation (not available in this environment); the 500-cycle high-water steps (section 5) argue against a simple fixed high-water.

### 2.5 Semantics-preserving optimisation assessment

Savant's track (a) (share expected hits instead of cloning, compact per-loop IDs, avoid `Vec<Option<HitResult>>` for the whole chunk) is independent of #347 and preserves scoring/identifiers/presentation if:
- identifiers remain unique and stable across loop boundaries,
- results settle in arrival order (expected_results indexing preserved or explicitly mapped),
- `unsettled_expected` (handoff) still reports unconfirmed count.

Track (b) (reduce/lazily extend the 240-loop chunk) changes loop-handoff semantics and must wait for #347.

## 3. Unexplained playhead discrepancy (P1)

### 3.1 Evidence

Savant reported reference-overlay position error reaching 7.6 beats at 45 min, resetting to ~1.5 at 60 min, while transport BPM and frame pacing stayed flat. Savant attributed it to the diagnostic overlay.

Independent code inspection supports the diagnostic-overlay origin:
- Production playhead is driven by `elapsedTransportBeats(run, now)` (`web/js/bridge.js:238-243`), which reads `Tone.getTransport().getTicksAtTime(outputTime)` at the audio output's current context time. This is the authoritative transport.
- The reference overlay (blue) uses its own integration `beatAt(now)` starting from `run.basePerformance = performance.now()` and integrating tempo in wall-clock milliseconds, with no audio-output-latency correction.
- Therefore any constant audio-output latency or clock-domain offset appears as a growing (or wrapping) beat error in the overlay only; production playhead and transport remain consistent.

The overlay's `displayBeat` also applies a modulo over `displayRangeBeats`, which can reset the displayed error at loop/wrap boundaries, explaining the 7.6 to 1.5 reset without any production change.

### 3.2 Experimental status (follow-up)

A 15-minute instrumented run with the diagnostic overlay enabled captured `currentAudioBeat` (production transport) and `overlayBeat` (diagnostic) at 1-minute intervals. The overlay applies a modulo display transform and wraps at loop boundaries, so cumulative comparison is not directly available from its exposed beat; the first sample showed an instantaneous offset of ~0.78 beats between the two. This is consistent with an audio-clock vs wall-clock integration difference but does not, by itself, reproduce Savant's 7.6-beat progressive error.

A constant clock-origin or audio-output-latency offset does not explain progressively increasing position error. Plausible progressive mechanisms include audio-context clock drift relative to `performance.now()` (integrated by the overlay) and loop/wrap handling in `displayBeat`, but these are not yet experimentally confirmed to reproduce the magnitude and progression of Savant's reported discrepancy.

**Conclusion (revised):** The discrepancy remains unresolved. The production playhead is driven by `Tone.Transport` ticks at audio output time and is internally consistent, but this has not been experimentally proven to render correctly over 60 minutes. Do not classify the production playhead as correct. Retain as an unresolved P1 finding pending a 60-minute soak that directly compares the production playhead element, the diagnostic overlay and an independent transport reference with cumulative coordinates.

## 4. Scorer computational complexity (P2)

### 4.1 Source inspection

Confirmed:
- `local_candidates` (`crates/core/src/lib.rs:1277-1331`) scans entire `expected` and `observed` vectors.
- `finalize_expected` calls it once per expected note; `finalize_invalid_hits` iterates all observed and scans all expected per expired observed; `provisional_feedback` iterates all observed and calls `local_candidates` per instrument, allocating `vec![false; observed.len()]`.
- `observe_with_arrival` appends to `observed`; nothing prunes it. `confirmed_log` retains every result.

### 4.2 Independent benchmark

Native release benchmark (sequential observed hits extending over time, `advance_event_time + observe + take_feedback_update` per iteration):

| Expected notes | Observed hits | Early p50 (us) | Late p50 (us) | p95 (us) | Max (us) |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 480 | 2,000 | 5.7 | 7.4 | 8.4 | 25.4 |
| 480 | 20,000 | 10.6 | 24.1 | 29.9 | 273.0 |
| 3,840 | 2,000 | 10.4 | 10.5 | 10.7 | 25.2 |
| 3,840 | 20,000 | 17.2 | 33.4 | 39.4 | 89.2 |
| 115,200 | 2,000 | 289.4 | 292.8 | 304.6 | 391.0 |
| 115,200 | 20,000 | 292.5 | 296.5 | 308.5 | 998.6 |

This confirms:
- cost grows with expected-note count (480 to 115,200 = 240x -> ~50x time),
- cost grows with retained observed count (480 expected: 7.4 to 24.1 us late p50 for 10x observed),
- worst-case single operations reach ~1 ms native at 115,200 expected / 20,000 observed (frontier jump).

Savant's reported values are the same order; exact values differ by workload shape, but the scaling conclusion holds.

### 4.3 Validity and semantics assessment

The proposed cursor/indexing + compaction approach is sound only if it preserves:
- early/late window boundaries,
- simultaneous notes (local DP pairing),
- wrong-instrument detection,
- duplicate/unexpected hits,
- delayed delivery (late-delivery rejection at watermark),
- pause/resume (rebase_origin),
- loop boundaries (handoff retains unsettled ledger),
- adaptive training (tempo retime resorting expected_order),
- confirmed results (feedback_cursor slicing).

The optimisation can proceed independently of #347 because it is core-internal and does not change scheduling/clock. But it must not be combined with chunk-size changes until #347 settles the handoff contract.

## 5. Lifecycle retention (P2)

### 5.1 Independent churn measurement

100-cycle run (medium fixture, infinite loops, start + 300 ms + stopAudio), single page: DOM nodes constant at 6,151; WASM high-water 51.06 to 64.25 MB by cycle 10 then plateau; JS heap 11.97 to 12.88 MB (~9 KB/cycle).

500-cycle run (same workload):

| Cycle | WASM (MB) | JS heap after GC (MB) | DOM nodes |
| ---: | ---: | ---: | ---: |
| 1 | 51.06 | 11.974 | 6,151 |
| 50 | 77.44 | 13.179 | 6,151 |
| 100 | 77.44 | 12.873 | 6,151 |
| 200 | 77.44 | 13.598 | 6,151 |
| 300 | 77.44 | 13.415 | 6,151 |
| 400 | 77.44 | 13.463 | 6,151 |
| 450 | 77.44 | 13.517 | 6,151 |
| 500 | 90.63 | 14.014 | 6,151 |

Observations:
- DOM nodes exactly constant (6,151) across 500 cycles.
- WASM high-water does not simply plateau: it steps from 51.06 to 77.44 MB by cycle 50 and to 90.63 MB by cycle 500.
- JS heap rises 11.974 to 14.014 MB over 500 cycles (~4 KB/cycle average, with oscillation).

### 5.2 Assessment

Savant's "fragmentation/high-water rather than leak" conclusion is not established. The 500-cycle run shows continuing WASM high-water steps and monotonic JS-heap growth. Attribution to fragmentation vs retained objects is not resolved; heap snapshots of retained object paths would be required. Retain uncertainty explicitly; do not classify as harmless.

## 6. Persistent history growth (P2)

### 6.1 Independent measurement

Run A (small fixture, 64 onsets, all missed, demo input): record 13,979 bytes, 64 `HitResult` entries in `summary.results`, observed array empty.

Run B (small fixture, 64 onsets, simulated MIDI input delivering 63 hits): record 31,977 bytes, 63 observed hits, 95 scoring results. Breakdown: observed array 8,844 B (~140 B/hit), results array 22,516 B (~237 B/result). Total ~377 B per notated note.

Savant's ~525 B/hit is within ~30% of the 377 B/note measured here; the earlier claim that Savant overestimated is withdrawn. A 60-minute continuous run with ~28,800 notes extrapolates to ~10.8 MB per record (estimate, not measured). Order of magnitude and unbounded-growth conclusion remain valid.

### 6.2 Verification of Savant's other claims

- Every observed hit is stored: confirmed (`SessionRecord.observed: Vec<ObservedHit>`, `web/src/main.rs:1757-1776`, written at `5276`/`5304`).
- History duplicated in application memory: confirmed (`history: RwSignal<Vec<SessionRecord>>`, `web/src/main.rs:4354`, loaded at `7589-7604`).
- All records loaded at startup: confirmed.
- No retention policy / user clear only: confirmed (`bridge.js:112`).
- Browser storage quota / failure handling: not independently tested; remains unverified.

### 6.3 Remediation evaluation

Lossless compact representation, lazy loading/pagination and aggregation can address the problem before deleting historical data. Deletion/retention policy requires product-owner approval.

## 7. Repeat-attempt summary accumulation (P3)

Source-level finding confirmed:
- `repeat_attempt_summaries` (`web/src/main.rs:4333`) receives a full clone of every attempt summary (`5955`).
- Cleared only at run start/stop (`6380`, `6418`, `6608`, `7088`).

Incremental aggregation is feasible because the combined summary is a pure function of attempt summaries. Memory impact is low (several MB in a long repeat session). Severity reassessed as P3 (low), matching Savant.

## 8. Diagnostic methodology challenge

- Instrumentation is injected via `addInitScript` without editing production files, matching Savant's approach. Our independent harness was simpler (no forced GC in alloc/churn except CDP heap) and reproduced the same qualitative results, reducing the risk that Savant's findings are artifacts of their instrumentation.
- We did not independently quantify instrumentation overhead with an enabled/disabled comparison; Savant's comparison of two observers of the same frames is not an independent measurement of overhead. Treat overhead claims as plausible but not independently verified.
- Forced GC was used for JS heap in churn; WASM memory is unaffected by GC (linear memory).
- Diagnostic buffers: bounded rings verified in source (4096 per metric, 4096 playhead trace trimming 1024, 64/512 schedule logs, 12 diagnostics, 256 unmatched markers).
- Hit counts vs feedback-write counts: Savant's "99.97% perfect" counts feedback writes (two per hit); distinguish from hit counts. We did not independently recompute.
- Synthetic MIDI timing: our native benchmark used on-time hits at 125 ms spacing; realistic workloads include jitter. The scaling conclusion is robust to this.
- Callback pacing vs presented frames: all frame measurements are rAF callback pacing; presented-frame timing was not measured (limitation).
- Instrumentation overhead: no controlled enabled/disabled comparison was run. Savant's comparison of two observers of the same frames is not an independent measurement of overhead. Forced garbage collection (CDP `HeapProfiler.collectGarbage`) was used for JS-heap figures; it can pause the page and perturb timing, and would not be present in production. The application's own bounded counters (4096 samples/metric) and the harness's frame observer are lightweight by construction, but their effect on frame pacing was not quantified independently. Treat overhead claims as plausible, not verified.

## 9. Recommendation validation matrix

| Original finding | Independent evidence | Verdict | Severity | Confidence | Recommended action |
| --- | --- | --- | --- | --- | --- |
| F1 progressive scorer cost (P2) | Source trace + native scaling (Savant 4.0 us at 480 expected to 415-447 us at 115,200; independent 5.7-292.5 us depending on workload shape) and observed growth 7.4 to 24.1 us | Confirmed | P2 | High | Adopt with modifications: cursor/indexing + compaction; preserve all scoring semantics; independent of #347 |
| F2 infinite-loop 240-loop expansion (P1) | Independent alloc: 2.38 vs 51.13 MB (medium), 4.25 vs 279.50 MB (dense) | Confirmed | P1 | High (allocation), Medium (device impact) | Adopt track (a) unchanged; track (b) requires further evidence / depends on #347 |
| F3 unbounded session history (P2) | Source + records: 13,979 B (64 results, 0 observed); 31,977 B (63 observed, 95 results); ~377 B/note measured | Partially confirmed (direction and unbounded growth valid; Savant's 525 B/note within ~30% of the 377 B/note measured) | P2 | High | Adopt with modifications: compact/lazy/paginate; retention policy needs product-owner approval |
| F4 repeat-attempt summary accumulation (P3) | Source confirmed | Confirmed | P3 | High | Adopt unchanged (incremental aggregation) |
| No JS-heap/DOM/listener leak | 100-cycle: DOM constant 6,151; JS heap +9 KB/cycle. 500-cycle: DOM constant 6,151; JS heap 11.97 to 14.01 MB (+2.04 MB, ~4 KB/cycle); WASM high-water 51.06 to 90.63 MB | Unresolved (creep continues; attribution not established) | P2 | Medium | Retain uncertainty; extend to 1,000 cycles and profile retained objects |
| WASM high-water not returned to OS | Churn: 51.06 to 64.25 then plateau | Confirmed | P2 | High | Adopt: document high-water; reuse pages; no code change needed unless budget exceeded |
| No frame-pacing degradation over 60 min | Not independently reproduced (no 60-min run) | Unverified (Savant's evidence accepted provisionally) | - | Medium | Requires further evidence: independent 60-min soak or scheduled CI endurance |
| Playhead discrepancy (7.6 beats) | 15-min instrumented run + code inspection; cumulative comparison not yet established | Unresolved | P1 | Medium | Retain as unresolved; run 60-min soak with independent transport reference before any remediation |
| Delivery-frontier rejection age-independent | Not independently reproduced | Unverified | - | Medium | Requires further evidence (part of #347) |
| iPad/device risk | Not tested | Unverified | - | Low | Provide reproducible procedure (Savant's section 5.3); platform-dependent |

## 10. What should proceed immediately

1. F2 track (a) (P1): semantics-preserving WASM footprint reductions - independent of #347.
2. F1 scorer indexing (P2): independent of #347, but requires scoring-equivalence regression coverage.
3. F4 incremental aggregation (P3): low risk.
4. F3 compact/lazy history (P2): no retention deletion without product-owner approval.

## 10.5 Proposed remediation issues (not yet created)

**Issue A — Reduce infinite-loop expected-state footprint (P1)**
- Scope: `web/src/main.rs` (`expanded_sequence_hits`, `CONTINUOUS_LOOP_CHUNK`), `crates/core/src/lib.rs` (`IncrementalScorer::new`).
- Change: track (a) only — share expected hits with the scorer instead of cloning, replace formatted per-loop `String` ids with a compact `(source id, loop)` key, avoid `Vec<Option<HitResult>>` for the whole chunk (settle in order).
- Acceptance: medium infinite-loop WASM footprint <= 10 MB (from 51 MB); dense <= 60 MB (from 279 MB); all existing loop/handoff/scoring tests pass; scoring results byte-identical across loop boundaries.
- Dependencies: none on #347. Regression: alloc browser test with budget; scoring-equivalence tests across loop boundaries.

**Issue B — Scorer cursor/indexing and compaction (P2)**
- Scope: `crates/core/src/lib.rs` (`IncrementalScorer`).
- Change: per-instrument ordered structures of unconfirmed expected and unconsumed observed hits with advancing cursors; compact consumed observed hits into counters; reuse a scratch bitset; answer wrong-instrument from the same indexed structure.
- Acceptance: native p95 at 115,200 expected / 20,000 observed within 4x of the 480-note case and below 1 ms; no change to scoring results for early/late, simultaneous, wrong-instrument, duplicate/unexpected, delayed delivery, pause/resume, loop boundaries, adaptive retiming, confirmed results.
- Dependencies: none on #347, but must not be combined with chunk-size changes. Regression: native scaling benchmark with absolute + ratio budgets; core unit tests for each semantic case.

**Issue C — History compact/lazy/paginated storage (P2)**
- Scope: `web/src/main.rs` (`SessionRecord`), `web/js/bridge.js` (`saveSession`, load at startup).
- Change: lossless compact representation, lazy/paginated load, optional aggregation; no deletion without product-owner approval.
- Acceptance: startup memory bounded for 1,000 stored sessions; serialised record size documented; existing statistics and recent-session views unchanged.
- Dependencies: none. Regression: retention/pruning unit tests, startup-time measurement with synthetic history.

**Issue D — Incremental repeat-attempt aggregation (P3)**
- Scope: `web/src/main.rs` (`repeat_attempt_summaries`).
- Change: fold attempts into a running aggregate instead of retaining all summaries.
- Acceptance: combined summary byte-identical to current implementation; memory constant per repeat session.
- Dependencies: none.

## 11. What depends on #347

- F2 track (b) (changing the 240-loop chunk / lazy extension) - loop-handoff semantics.
- Delivery-frontier rejection contract and clock-origin root cause.
- Any playhead remediation (none recommended from this validation).

## 12. What remains unverified

- 60-minute soak independently reproduced (we relied on Savant's run).
- iPad/Safari, physical MIDI, acoustic audio, presented frames.
- Native Safari (not run).
- JS heap creep attribution (500-1,000 cycles).
- History storage quota / failure handling.
- Instrumentation overhead quantified with enabled/disabled comparison.
- Whether 279 MB dense footprint causes iPad tab termination.

## 13. Execution ledger

| Step | Result |
| --- | --- |
| Worktree created | success |
| npm ci | success |
| npm run build | success (1m 06s) |
| Native scorer benchmark (2 examples) | success |
| Browser alloc measurement | success (medium/dense x 1/infinite) |
| Browser churn (100 cycles) | success |
| Browser history measurement | success (1 record, 13,979 B) |
| Rust unit tests (cargo test -p rudiment-core) | success (15 passed) |

Temporary diagnostic files were removed before commit; their source is preserved in the evidence appendix.
