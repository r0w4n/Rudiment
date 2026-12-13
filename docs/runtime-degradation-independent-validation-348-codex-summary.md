# Runtime degradation independent validation #348 - executive summary

Independent validation of Savant (PR #370), at audited commit `7b0a067dcc3997b02fa0d90a01bf54fd571e2aca`, on Apple M4 / macOS 26.6.2 / headless Chrome. Full evidence in the technical report and evidence appendix.

## Executive answers

1. **Is Savant's investigation reliable?** Mostly yes for allocation, scorer scaling, history and lifecycle high-water. It is overstated in per-hit history size (~525 vs ~220-340 bytes) and in the 60-minute playhead discrepancy's implications. Its "no leak" conclusion is plausible but not proven for the small JS-heap creep. Overall: reliable with documented overstatements.

2. **Is excessive WASM allocation confirmed?** Yes. Independent reproduction: medium 2.38 MB (1 loop) vs 51.13 MB (infinite); dense 4.25 MB vs 279.50 MB. Caused by `CONTINUOUS_LOOP_CHUNK = 240` eagerly expanding expected hits, cloning them and allocating a result slot each.

3. **Is there evidence of an actual memory leak?** No proven leak. WASM high-water rises then plateaus (51.06 to 64.25 MB by cycle 10, then flat). JS heap creeps ~9 KB/cycle, unexplained but small. DOM nodes exactly constant. Retain uncertainty for the JS creep.

4. **Does performance deteriorate with session age?** Not demonstrated. Savant's 60-minute soak (not independently reproduced) showed flat frame p95 (17 ms), flat hit lateness, no transport drift. Our shorter runs agree. Reduced CPU, not age, worsens tails.

5. **What explains the 7.6-beat playhead discrepancy?** Unresolved. A 15-minute instrumented run captured production `currentAudioBeat` vs overlay `overlayBeat` (instantaneous offset ~0.78 beats at minute 0, overlay wrapping at loop boundaries). A constant clock-origin offset does not explain progressive error; audio-clock drift and loop/wrap handling are plausible but not experimentally confirmed. Retain as unresolved P1; do not classify production playhead as correct.

6. **Are the scorer and history findings valid?** Scorer: confirmed (native scaling 289 us at 115,200 expected notes; observed-count growth 7.4 to 24.1 us). History: confirmed in direction and unbounded growth, but per-hit size overstated ~1.5-2x (measured record 13,979 B for 64 results).

7. **Which remediation tasks should proceed immediately?**
   - F2 track (a): semantics-preserving WASM footprint reductions (P1, independent of #347).
   - F1: scorer cursor/indexing + compaction (P2, independent of #347, with equivalence tests).
   - F4: incremental repeat-attempt aggregation (P3).
   - F3: compact/lazy/paginated history (P2, no deletion without product-owner approval).

8. **Which tasks depend on #347?**
   - F2 track (b): changing the 240-loop chunk / lazy extension.
   - Delivery-frontier rejection contract and clock-origin root cause.
   - Any playhead remediation (none recommended).

9. **What remains unverified?**
   - Independent 60-minute soak; iPad/Safari and physical MIDI/audio; native Safari; JS-heap creep attribution (500-1,000 cycles); history storage quota/failure handling; instrumentation overhead with enabled/disabled comparison; whether 279 MB dense footprint causes iPad tab termination.
