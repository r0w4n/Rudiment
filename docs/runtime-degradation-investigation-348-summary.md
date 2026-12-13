# Runtime degradation investigation #348 — executive summary

Investigation only, at `7b0a067dcc3997b02fa0d90a01bf54fd571e2aca` on Apple M4 / macOS 26.6.2 / headless Chrome 158.0.8127.109, using a deterministic 30-bar exercise in ∞ LOOPS with the metronome and a simulated Web MIDI kit hitting every sixteenth note. Full evidence and reproduction are in [the technical report](runtime-degradation-investigation-348.md) and [evidence appendix](runtime-degradation-investigation-348-evidence.md).

## 1. Does Rudiment deteriorate during prolonged use?

**No time-dependent deterioration was reproduced** in a genuine 60-minute foreground session. Frame p95 stayed 17 ms at 0/15/30/45/60 minutes (per-minute HUD averages 18.3/18.3/18.3/18.5 ms), long tasks after startup were zero, event-loop p95 stayed 3–4 ms, and the 60-minute run ended cleanly. Two quantities do grow: WASM linear memory (a fixed ∞-loop reservation plus run-scoped scoring state) and per-hit scoring cost (0.1→0.5 ms p95). Neither moved frame pacing or hit accuracy in this test. Under reduced CPU the tail worsens, but that is load, not age.

## 2. Is there evidence of a memory leak?

**No for the JS heap, DOM, listeners and audio nodes.** Retained JS heap after forced GC plateaus at ~12 MB from minute 15 to 60, DOM nodes vary by 7 elements, every application listener category balances, and active audio voices stay ~30. Across 100 lifecycle cycles, DOM nodes are exactly constant and listeners return to the same base. WASM linear memory rises from 53.6 to 62.1 MB and never shrinks, but the Rust data is released when the exercise changes (JS heap drops 10.6→7.5 MB); the pages stay reserved. That is a high-water mark, not a demonstrated leak. Persistent session history grows by design (§3).

## 3. Does resource consumption grow without an appropriate bound?

**Yes, in two places.** (a) Session history is append-only and stores every observed hit: measured 33.6 kB per short run and ~525 bytes per hit, extrapolating to ~15 MB for one 60-minute continuous record, all re-loaded at startup. (b) ∞-loop practice eagerly expands 240 loops of expected hits: WASM memory is 2.4 MB before and **53.6 MB** after starting the medium exercise, **293 MB** for the dense exercise, versus 2.5/4.7 MB for a single loop. Diagnostic buffers themselves are properly bounded.

## 4. Does timing accuracy deteriorate?

**Not in the tested conditions.** A 10-second transport regression at every checkpoint measured 120.0004–120.0006 BPM against a nominal 120, the scheduled metronome offset spanned only 0.24–0.29 ms within each window and 0.26 ms across the hour, and mean hit lateness was flat at 8.37–8.66 ms with 99.97% Perfect feedback. A 15-minute repeat measured signed hit error mean +5.48 ms, SD 5.30 ms (n=7,209): a half-frame positive bias from rAF dispatch, not drift. The cold-start origin offset from #366 is a startup effect, not cumulative drift. A MIDI event stamped 150 ms in the past was rejected identically on a fresh page and after 60 minutes, so that delivery limit is age-independent.

## 5. What causal relationships have been demonstrated?

- **Demonstrated:** the scorer's linear scans over retained expected/observed hits cause per-hit cost to grow with expected-note count and session length (source trace plus native scaling: p50 4.0 µs at 480 expected notes versus 415–447 µs at 115,200; browser p95 0.1→0.5 ms over the hour).
- **Demonstrated:** the 240-loop expansion causes the large WASM footprint (controlled 1-loop versus ∞ comparison on two fixtures).
- **Demonstrated:** accurately timestamped input delivered after the scoring frontier causes a fail-closed scoring stop, independent of session age; it belongs to #347's delivery contract.
- **Demonstrated:** reduced CPU availability (4×/6× throttle, four concurrent pages) increases worst-case stalls (frame max 217–667 ms versus 67–100 ms) and shifts hits from Perfect to Good/Late/Missed.
- **Not demonstrated:** that memory growth causes timing degradation. Both occurred, but frame pacing and hit accuracy stayed flat while WASM grew, so the correlation does not support that causation.

## 6. What should be fixed first?

1. **F2 (P1): the ∞-loop memory reservation.** Start with semantics-preserving reductions (share expected hits instead of cloning, compact per-loop IDs, avoid a result slot per expected note); only change the 240-loop chunk semantics after #347 settles the clock/handoff contract.
2. **F1 (P2): scorer indexing.** Advance per-instrument cursors and compact consumed observed hits so per-hit cost stops growing with session length.
3. **F3 (P2): history retention.** Cap or aggregate old sessions, stop duplicating every observed hit, and load history lazily.
4. **F4 (P3): repeat-attempt summaries.** Fold attempts incrementally.

## 7. What remains unverified?

- iPad/Safari and physical drum-kit behaviour, audible metronome accuracy, and presented-pixel smoothness: no hardware was available; a concrete iPad procedure is provided.
- Native Safari on this Mac was not run (remote automation is not enabled); Playwright WebKit is not Safari and was not substituted.
- Real tab background/foreground (simulated through the page lifecycle API here), V8 GC pause traces (not exposed), and compositor/GPU frame timing.
- Whether the 293 MB dense ∞-loop footprint actually causes iPad tab termination, and whether WASM high-water creep under churn continues linearly over thousands of cycles.
- Long-term (months) impact of the unbounded history.
- The cold-start clock-origin root cause and the delivery-ordering contract remain with #347.
