# P1 playhead-judder remediation traceability and assurance review (issue 73)

Assurance-only follow-up to the closed P1 issues #35 (F01), #36 (F02), #37 (F03),
#38 (F06), #39 (F07), #40 (F16), #41 (F20) and #42 (F24), against the residual
symptom: the notation playhead still judders on visual metronome beats on the
2022 iPad Air, while macOS Safari is smooth.

This document reconciles **current `main`** (audited at `5524fd5`, clean tree)
against each closed issue's requirement, records the implementation and
verification evidence, states the demonstrated residual gaps, and scopes them to
the open follow-ups #74–#76. It does not repeat any closed issue's
implementation scope; no code change was required or made.

## Method

- Static reconciliation of each closed issue's merged PR body (#43, #46, #48,
  #53, #62, #64, #65, #66) against the current source tree, module by module.
- Verification evidence is restricted to checks that exist and were actually
  run: focused Playwright suites, Rust/JS unit tests, and the existing
  performance instrumentation (`scripts/performance/run.mjs`,
  `scripts/performance/frame-metrics.mjs`).
- One fresh desktop instrumentation record (Linux x64, headless Chromium,
  `npm run perf:fast`) was produced for this review; see
  [Fresh instrumentation record](#fresh-instrumentation-record).
- No physical iPad, Web MIDI hardware or speaker/audio route was available in
  this environment. Nothing below claims device validation; see
  [Physical-device limitations](#physical-device-limitations).

## Traceability matrix of closed P1 requirements

| Issue (F-id)                                                         | Requirement (condensed)                                                                                                               | Implementation evidence on current main                                                                                                                                                                                                                                                                                                                 | Verification evidence                                                                                                                                                                                                                                                       | Status                                        | Residual work → follow-up                                                                                                                                 |
| -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| #35 (F01) Bound main-thread work around playhead rendering           | Single transport frame retained; scoring and feedback out of the playhead frame's callback batch; honest scheduling comments          | `web/js/bridge.js` `deferTick` (L445) / `flushPendingTick` (L449) dispatch the scoring/UI tick as a macrotask with newest-tick coalescing; `queueScoreFeedback` (L1913) applies feedback in a macrotask behind a frame-aligned rAF fence; corrected comments at both sites; practice-duration checkpoint cadence raised 5 s → 30 s                      | `PERFORMANCE.md` "Main-thread frame budget and callback/task ordering (issue 35)"; `tests/e2e/performance-correctness.spec.ts` "feedback SVG paint runs as a task after the coalescing frame renders…", plus rewind-recovery and high-rate-feedback tests                   | Implemented and verified (desktop)            | Macrotask is not a presentation fence; attribution to the device symptom remains unproven. Inter-frame contention quantification → #75                    |
| #36 (F02) No hidden diagnostics rendering on raw MIDI                | Gate formatting + reactive publication on explicit observation                                                                        | `web/src/main.rs` `DiagnosticSample` non-reactive ring, `diagnostics_observers` count (L2099/2584), `publish_ring_snapshot` (L915) with 100 ms rate bound; keyed `<For>` rows                                                                                                                                                                           | `tests/e2e/midi-diagnostics-gating.spec.ts` "hidden MIDI diagnostics perform no diagnostic-list mutations…", "visible diagnostics stay bounded…"; `web/src/main.rs` unit tests (ring boundedness/newest-first, line-format preservation)                                    | Implemented and verified                      | None known; reopening seeded from the ring is tested                                                                                                      |
| #37 (F03) Incremental presentation updates instead of full snapshots | Merge in place; serialize once per visual commit                                                                                      | `web/src/main.rs` `FeedbackPresenter` (L1676) with revision + dirty flag; `take_commit` (L1725) consumed at L3146 in the transport frame's feedback turn; merge reports change instead of whole-vector compare                                                                                                                                          | Unit tests `merge_live_feedback_reports_whether_the_projection_changed`, `visual_commit_payload_proxy_across_long_iterations` (L6187/6246); browser tests in `performance-correctness.spec.ts` and `rudiment.spec.ts` restart/replay sets                                   | Implemented and verified                      | Bytes per commit still grow with projection size (full-array wire format kept by design) — noted, not a demonstrated device gap; no open issue targets it |
| #38 (F06) Incremental unmatched markers                              | Keyed diff; never recreate unchanged nodes                                                                                            | `web/js/bridge.js` `applyUnmatchedMarkers` (L1747) + `sameUnmatchedMarker` (L1725); order restore via `insertBefore` only when out of place                                                                                                                                                                                                             | `tests/e2e/rudiment.spec.ts` "keyed unmatched marker updates only touch the markers that changed" (0 structural mutations on confirmation-only, exactly 1 add with 200 unchanged, in-place correction, eviction)                                                            | Implemented and verified                      | None known                                                                                                                                                |
| #39 (F07) No repaint of visually unchanged feedback                  | Compare visible signature, not semantic fields; reuse halo nodes                                                                      | `web/js/bridge.js` visible-signature compare in the judgement diff; opt-in counters `feedback_visible_mutations`, `feedback_geometry_fallbacks`, `feedback_reused_judgements` (L1805)                                                                                                                                                                   | `tests/e2e/rudiment.spec.ts` "confirmed judgements reuse visually unchanged notation feedback", "chord feedback keeps each notehead halo…"                                                                                                                                  | Implemented and verified                      | None known                                                                                                                                                |
| #40 (F16) Reduce visual metronome interference                       | Profile channels independently; remove per-frame/per-beat bookkeeping; keep phase-safe arming                                         | `web/js/bridge.js` `visualMetronome` (L208): cached root with `isConnected` policy, cached needle duration, direction-tracked `updateTiming`, `metronome_pulse/lights/needle_arm_ms` metrics (L252–266); `metronome_visual_jitter_ms` (L361) recorded against the scheduled audible-beat time                                                           | `tests/e2e/metronome-visuals.spec.ts` (6 tests: sweep continuity, resize re-arm, pulse arming on integer beats, pre-armed highlight, highlight waits for audible beat, tempo-map traversal); `PERFORMANCE.md` "Visual metronome interference investigation (issue 40, F16)" | Implemented and verified (desktop)            | The randomized channel matrix (all-off / lights / pulses / needle / all-on × MIDI × click) on a physical iPad is still outstanding → #74                  |
| #41 (F20) Verify physical MIDI wrapper timestamps                    | Investigation first; no adaptation without measurements                                                                               | Wrapper identified: WebMidi.js 3.3.1 forwards `MIDIMessageEvent.timeStamp` verbatim; `receiptMs` captured at hand-over; diagnostics audit line (stamp domain, monotonicity, burst runs, max receipt delay); watermark late-delivery rejection untouched; `docs/midi-timestamp-audit.md`                                                                 | `tests/e2e/midi-diagnostics-gating.spec.ts` "diagnostics surface wrapper stamp domain, receipt delay and burst audit"; `web/src/main.rs` unit tests (StampDomain classification, audit summary)                                                                             | Implemented and verified (static + simulated) | Physical wrapper timestamp/burst capture on the iPad is blocked on device access; decision gate documented → no further code until measured               |
| #42 (F24) Reliable frame-pacing and presentation metrics             | Refresh-relative pacing, missed-frame clusters, trajectory residuals, honest latency labels, device identity, uninstrumented baseline | `scripts/performance/frame-metrics.mjs` (pure analysis); `scripts/performance/run.mjs` steady-playback matrix (`notation_metronome`, `notation_midi`, `highway_midi`) pairing frame interval + `#playhead[data-beat]` + `rudiment.currentAudioBeat()`; `estimated_dropped_frames` refresh-relative; `report.unsupported` block for presentation latency | `tests/unit/frame-metrics.test.mjs` (6 fault-injection tests); `report.steadyPlayback` present in every fast-tier report; `PERFORMANCE.md` "Steady-playback frame pacing and presentation metrics (issue 42)"                                                               | Implemented and verified                      | Physical device session using the documented capture protocol; desktop cannot measure presented pixels                                                    |

**Conclusion of the matrix:** every closed P1 issue's accepted remediation is
still present on current `main`; no regression of a closed fix was found. No
demonstrated gap falls outside the scope of the open follow-ups #74–#76.

## Residual symptom analysis and mapping to open issues

The iPad beat-synchronous judder is attributed but unproven. What the closed
fixes establish, and what remains:

1. **Aggregate visual-off control.** Independent diagnostic channel switches
   exist (`metronomeVisual`, `metronomeNeedle`, `metronomePulses`,
   `stateTick`, `perfCounters` — `setDiagnostic`, `web/js/bridge.js` L1541), and
   the scoring/UI tick has its own switch, but whether a _single_ true
   aggregate visual-off control exists is not yet established, and the
   #40/F16 randomized device matrix was never run. This is #74's declared
   scope; it explicitly says not to repeat #40's profiling or #42's metrics.
2. **Clock projection.** The playhead position is sampled in the transport
   frame callback; callback-delay discontinuities and their beat correlation
   need the residual/trajectory analysis #75 defines. The instrumentation
   already exists (`frame-metrics.mjs`), so #75 is measurement-first, not a
   rebuild.
3. **Hidden SVG playhead mirror (F11).** Already absent from current `main`:
   the low-cadence hidden mirror that was tried during the practice-time work
   was **tried and reverted** (documented in `PERFORMANCE.md`, "…A low-cadence
   hidden-SVG playhead mirror was also tried and reverted"), and reconciliation
   found no hidden or mirrored playhead element in `web/js/bridge.js`; the
   per-frame sampler's `#playhead[data-beat]` read relies on the real playhead.
   Per #76, that is evidence to close without implementation.
4. **Everything else.** No additional demonstrated gap was identified; any
   redesign (e.g. replacing the beat-synchronous visuals with a lightweight
   indicator) is gated on #74's comparative device evidence, per that issue.

## Fresh instrumentation record

One fresh desktop record was produced for this review: 2026-11-29,
`performance-results/fast.json` (gitignored, run from `npm run perf:fast` on
this branch; Linux x64 GitHub Actions runner, Node 22, headless Chromium 158,
fresh production build — no stale `dist/`). The fast tier runs the reported
symptom configuration first (`notation_metronome`: Notation view with visual
metronome + audible click, no MIDI), then adds synthetic MIDI
(`notation_midi`), and the Highway renderer as comparison (`highway_midi`):

| Channel              | Click | Refresh median | Pacing p95 (interval ÷ refresh) | Missed frames / clusters | Max position-residual delta | Fault flags |
| -------------------- | ----- | -------------- | ------------------------------- | ------------------------ | --------------------------- | ----------- |
| `notation_metronome` | on    | 16.70 ms       | 1.0000×                         | 0 / 0                    | 0.0045 beats                | none        |
| `notation_midi`      | on    | 16.70 ms       | 1.0033×                         | 0 / 0                    | 0.0170 beats                | none        |
| `highway_midi`       | on    | 16.70 ms       | 1.0000×                         | 0 / 0                    | 0.0239 beats                | none        |

Supporting readings from the same run:

- `audio_scheduling_ms` p95 0.40 ms (n=246): click scheduling onto the Tone
  timeline is bounded well below a frame.
- `midi_event_to_mutation_ms` p95 32.19 ms with `mutationLatency` 12/12 samples
  resolved by MutationObserver (0 by the 250 ms cap) — no timeout-inflated
  samples in this run.
- The constant `audioBeat − beat` skew (~0.033 beats, ≈ the transport
  output-time offset) stays constant across the steady windows; the per-frame
  residual delta p50 is 0.00036 beats (p95 0.0015, max 0.0045), i.e. no
  beat-correlated discontinuity in the desktop record. The instrumentation
  overhead comparison (`instrumentationOverhead.pacingP95DeltaMs` = 1.01 ms)
  bounds the sampler's own pacing cost.
- `unsupported` is recorded explicitly in the report:
  `paint_presentation_latency` and `input_to_visible_latency` cannot be
  measured headless.

Interpretation: on this desktop record the displaced playhead stays continuous
with the audible transport in the reported symptom configuration, and callback
pacing shows no missed frames — consistent with the closed issues' finding that
the iPad symptom cannot be reproduced or refuted from desktop observations.
This is exactly the instrumentation #74/#75/#76 are specified to reuse on the
physical device; it is not a refutation of the device report.

## Physical-device limitations

- No physical iPad, external drum kit, speaker or USB MIDI route was available;
  the 2022 iPad Air symptom cannot be reproduced, measured or refuted here.
- Headless desktop Chromium exposes no compositor presented-pixel or GPU frame
  telemetry. Callback pacing, trajectory residuals and mutation latency are
  necessary diagnostics, not presented-frame smoothness; the harness reports
  this explicitly (`report.unsupported`).
- Simulated Web MIDI does not validate USB, driver, device or speaker latency.
  WebMidi.js 3.3.1 wrapper timestamp behaviour on iPadOS WebKit is documented
  as an open measurement question (`docs/midi-timestamp-audit.md`).
- The required physical-device session, and the protocol to run it, are already
  documented: `PERFORMANCE.md` ("Steady-playback frame pacing and presentation
  metrics (issue 42)" → "Physical iPad validation steps (still outstanding)").

## Verification commands

```sh
npm run qa:quick            # lint/format/rust static checks
npm run qa:unit             # Rust workspace + JS unit tests
npm run perf:fast           # fresh build + steady-playback instrumentation record
cargo test -p rudiment-web --locked
node --test tests/unit/frame-metrics.test.mjs
npx playwright test tests/e2e/performance-correctness.spec.ts
npx playwright test tests/e2e/metronome-visuals.spec.ts
```

For this review, `qa:quick`, `qa:unit` and `perf:fast` were run on the audited
tree and all passed; the per-issue focused tests listed in the matrix were run
as part of their originating PRs and are recorded there. Relative performance
comparisons are diagnostic-only in this environment (macOS/arm64 checked-in
baseline vs Linux/x64 runner); absolute budgets were enforced and passed.

## Beat-dot pulse investigation, 3 December 2026

**Physical iPad verification of the candidate is pending.** In desktop WebKit, entering and leaving the beat dot's 180 ms scale effect caused repeated paints well outside the metronome. Keeping the existing neutral transform applied on either side of the pulse removed those extra large-tile paints. The lights, pulse, glow and needle retain their original appearance and scheduled times.

### iPad baseline

The reporter supplied paired Safari timeline exports with screenshots disabled. Each window starts at its first recorded rendering frame and lasts 15 seconds. Both contain 901 frame starts. Percentiles use the 900 successive intervals. A near-full paint has an axis-aligned quad extent of at least 95% of 1180 × 688.

| Visuals | Paints/s | Near-full paints/s (count) | Interval p95 / p99 / max, ms | Clusters over 1.5× median refresh |
| --- | ---: | ---: | ---: | ---: |
| Off | 29.80 | 0.20 (3) | 18.85 / 20.96 / 27.02 | 1 |
| On | 39.47 | 2.20 (33) | 20.00 / 23.07 / 38.64 | 3 |

With visuals on, 30 near-full paints fell near 0.09 and 0.91 seconds modulo one second from capture start. Across a second boundary the two phases are about 183 ms apart. All 30 shared a frame with a small paint in the same header region (quad origin x = 400–540, y = 15–70, extent under 4,000 square pixels). Three additional paints occurred at 3.938, 7.938 and 11.938 seconds. The exports have no scheduled-beat markers or playhead coordinates. The spacing is consistent with the pulse length, but these traces alone cannot identify the element, place the paints on a precise musical subdivision, or establish what reached the display.

### Desktop isolation

The following captures compared baseline commit `9fe8d0b` with the pulse candidate on that same base. The controls used the same default Single Paradiddle exercise, Notation, 120 BPM, sixteenths, click on, no MIDI input, 1180 × 688 viewport and macOS arm64 Playwright WebKit 27.2. Each 4.5-second trace followed a separate unrecorded sampling window. Counters and screenshot capture were off. Values are paints per second. The tile column counts repeat paints of the same 512 × 512 top-left tile, which repainted alongside other score-area tiles. No single quad crossed the iPad near-full threshold in these windows.

| Channels | All paints/s, baseline → candidate | Large tile paints/s, baseline → candidate |
| --- | ---: | ---: |
| Off | 56.89 → 57.11 | 0.44 → 0.44 |
| Lights | 63.33 → 63.33 | 0.44 → 0.44 |
| Pulses | 90.22 → 59.11 | 4.44 → 0.44 |
| Needle | 57.11 → 57.33 | 0.44 → 0.44 |
| All | 93.56 → 65.33 | 4.44 → 0.44 |

In the all-on baseline, tile paints repeated shortly after the scheduled beat and again around 200 ms after it. Removing the glow while retaining scale left 20 tile paints. Retaining glow alone yielded two. Promoting the dot strip added a fifteenth metronome layer and still produced 20 tile paints. A 3D transform variant also produced 20. Changing **only** the scale animation's fill mode to `both` produced two. This keeps its existing `scale(1)` keyframes effective during lookahead and after the effect finishes. The existing stop and disable paths cancel it. The needle, highlight, shadows, overflow and ancestor stacking contexts needed no changes.

The transport frame commits the playhead before metronome label bookkeeping and defers the scoring/UI tick. At sixteenths the previous bridge also rewrote the accessible name 36 times in 4.5 seconds despite only nine beat changes. The candidate wrote it nine times. Beat/step and pulse timestamps now use the existing performance-counter switch. These housekeeping changes were measured separately from the fill-only control.

### Repeated 15-second desktop captures

A longer 30-bar exercise (Performance Medium) kept playback moving throughout these windows. Notation, 60 BPM, quarters, click on and no MIDI were held constant. The later all-on pair reversed build order. Frame intervals below are rAF callback intervals from the existing frame-metrics analysis.

| Build and channels | All paints/s | Large tile paints/s (count) | p95 / p99 / max, ms | Clusters |
| --- | ---: | ---: | ---: | ---: |
| Baseline, off | 32.07 | 0.27 (4) | 18 / 18 / 24 | 0 |
| Candidate, off | 32.00 | 0.27 (4) | 18 / 18 / 26 | 2 |
| Baseline, all, first | 51.47 | 2.20 (33) | 18 / 18 / 23 | 0 |
| Candidate, all, first | 36.60 | 0.33 (5) | 18 / 18 / 26 | 1 |
| Candidate, all, repeat | 36.73 | 0.33 (5) | 18 / 18 / 19 | 0 |
| Baseline, all, repeat | 52.67 | 2.27 (34) | 18 / 18 / 26 | 2 |

The five-channel matrix also ran on Highway at 120 BPM, eighths and click off. In 4.5 seconds all-on tile paints fell from 61 to 49. Pulses alone fell from 54 to 36. Highway already painted that tile 38 and 36 times in the respective visual-off controls. These counts include the moving Highway renderer.

A separate six-second, counters-on Notation run at 120 BPM and sixteenths paired the diagnostic playhead beat with the audio beat using the existing frame-metrics analysis. The maximum frame-to-frame change in their difference was 0.006 beats on each build, with zero flagged stalls or jumps. Among the 48 intervals crossing subdivision boundaries, p95 was 0.0022 beats on baseline and 0.0038 on the candidate. Away from boundaries both were 0.0022. One such run per build cannot establish a device trajectory improvement.

### Compare on iPad

1. Open the deployed baseline and the PR preview in separate Safari tabs on the same iPad. Confirm bridge builds `20261202-1` and `20261203-1` in diagnostics. Set the same exercise, bars, orientation, tempo, subdivision and click settings in both tabs. Start with the reporter's reproduction. Use a run long enough to cover warm-up plus 15 seconds of steady playback.
2. Leave both the reference overlay and performance counters off. Compare normal playback without recording, alternating the tab order. In Settings → Diagnostics, switch beat lights, sweep needle and beat pulses independently. Try all off, each alone and all on. Record which beat or sub-beat shows a hitch, direction of playhead motion, and whether it repeats on the same bar.
3. Repeat matched all-off and all-on captures at least twice per build. In Safari Web Inspector record Rendering Frames and Layout & Rendering, with Screenshots disabled. For the first 15 seconds from the first frame start, report paint events/s, near-full paints/s, p95/p99/max frame-start intervals and clusters over 1.5× each run's median. Match device refresh setting, viewport and zoom. Record perceived motion separately.
4. In a separate diagnostic run, enable performance counters and correlate `data-pulse` and `data-scheduled-at` with beat-dot animation start times, playhead position and audio beat. Use the existing playhead debug CSV for a trajectory comparison. Repeat with 60 and 120 BPM, quarter/eighth/sixteenth subdivisions, both views, click on/off and the physical MIDI kit connected/disconnected. Check count-in, tempo change, loop boundary, pause/resume, reset and hit feedback. Compare matched runs within each configuration.

A device pass requires both smooth perceived playback with all channels and a repeatable reduction of near-full paints toward the visual-off baseline. Rendering-frame timestamps and DOM trajectory measurements cannot establish display presentation or physical MIDI latency.
