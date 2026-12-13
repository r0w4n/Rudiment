# Independent timing validation — summary

Finalized 13 December 2026; primary measurements from 12 December, publication-base checks on 13 December. See the [detailed report](timing-sensitive-browser-test-independent-validation.md) and [reproducible evidence](timing-sensitive-browser-test-independent-validation-evidence.md).

## Is the original report reliable?

**Useful, but only partially reliable. Do not implement its recommendations unchanged or treat it as evidence that production timing is sound.** It correctly identifies how late synthetic dispatch can reduce accuracy and correctly rejects long synchronous waits. Independent controlled experiments reproduced 47% instead of 50% in all three blocked-dispatch runs and all three delayed-discovery runs.

All **48 unchanged target-test runs passed** on the original audited SHA and current main, with one, two and four workers. This M4/Chrome environment did not reproduce the Linux contention failure naturally. Three additional existing clock regressions passed. After main advanced to `a355526…`, a fresh build passed another **24/24 target runs** at one, two and four workers. Small samples and different hardware cannot establish CI failure rates.

## Material errors and omissions

1. **Cold-start clock inconsistency:** the stored first-click time differed from a later native output-clock projection of the same audio target by **58.6–61.4 ms** in four minimal cold-start samples. Four warmed samples differed by at most **0.03 ms**. This is an internal software measurement, not physical audible latency, but it invalidates ruling out conversion/startup error using an unrelated 4–8.5 ms steady-state residual.
2. **Real input delivery matters:** accurately timestamped input delivered about 150 ms later made the actual app stop scoring in 3/3 diagnostics. The scorer's nominal 32 ms delivery grace protects confirmed results; it does not make the app immune to event backlog. Real-device incidence and task ordering require measurement.
3. **PR #299 is worse than merely expensive:** its actual downbeat formula reads a clamped zero beat before playback starts. On this host it shifted the target 87.5–88.2 ms early and produced **0% accuracy in 3/3 runs**. Fifteen ~100 ms spins consumed about 1.5 seconds per bar and transport-frame gaps reached 118 ms. No audible dropout was established.
4. **Two workers are not a demonstrated fix:** the historical playhead CI log reports the 49.9 ms failure while running **two workers**. Local four-worker tests passing does not establish a portable threshold.
5. **Other overstatements:** rAF has no one-frame minimum lateness; a blank-page comparison does not isolate a specific app bottleneck; shared clock domains do not guarantee negligible error. Deleted diagnostic logs and an inconsistent per-run lateness table prevent fully auditing the original failure attribution.

## What should be implemented?

- **P1 — Investigate startup and delivery guarantees first.** Carry the cold/warm discrepancy and preserved-event-time delivery case into #347. Preserve fail-closed scoring and musical thresholds; determine a measured delivery/ordering contract before changing the frontier or clock origin.
- **P1 — Reject PR #299's busy-wait.** Pre-arm an asynchronous input driver against an explicit scheduled origin and run/iteration identity. Record intended time, event time, receipt time and per-hit/max lateness. Do not silently skip the first bar or backdate every test event.
- **P2 — Separate scoring semantics from real-time performance coverage.** Retain tests for on-time events delivered late, genuinely late strikes, and real-dispatch integration. Keep absolute responsiveness budgets and position/feedback correctness checks; do not substitute a loose stall bound or arbitrary retries.
- **P2 — Measure concurrency and app cost on the target runner.** Minimal profiling confirms playback adds CPU work, but all local controls maintained ~16.7 ms frames. Neither a disproportionate bottleneck nor a universally safe worker count was established.
- **P3 — Use virtual clocks only for suitable non-audio state tests**, and hand Central's unverified-remediation/reviewability findings back to its owners separately.

## Outstanding work and limits

Reproduce under the matching Linux/full-suite load; test startup/fallback/tempo/seek/handoff clock consistency across browsers; measure physical MIDI/audio/display paths; and evaluate delivery backlog ordering. #348 should carry the same timing metrics through its 60-minute soak and lifecycle checks. No physical-latency, iPad/Safari, memory-leak or long-session claim is made here.

The retained record includes 123 browser instances: 110 passed, nine stress/PR299 assertions failed, and four initial cold-clock attempts failed due to a diagnostic readiness bug. That bug was fixed and only those four cases were rerun once. Production code, existing tests, dependencies and workflows were not changed.

Publication-base rechecking brings the investigation total to **147 browser instances: 134 passed and the same 13 failures**. The original diagnostics remain pinned to the earlier measured main SHA; the new base was not silently substituted.
