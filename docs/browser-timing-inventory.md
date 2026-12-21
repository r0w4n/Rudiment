# Browser-spec timing inventory

Scope: every `tests/e2e/*.spec.ts` after the issue #461 spec split. Line numbers are from
the revision that introduced this inventory; re-run the audit command below after edits.

## Method

```bash
rg -n "performance\\.now\\(\\)|waitForTimeout|toBe(Less|Greater)Than" tests/e2e
```

Each entry is classified as one of:

- **Scheduled driver** - the MIDI/animation event time comes from the transport or
  animation schedule (`performanceTime`, `data-scheduled-at`, `animation.startTime`).
- **Timeline/scale-free assertion** - the assertion compares authoritative values
  (beats, monotonicity, robust statistics) rather than callback arrival.
- **Observation only** - a wall-clock value is recorded for diagnostics, a retry
  deadline, or a timeout; it does not decide a musical assertion.
- **Residual** - still wall-clock based and not yet converted; recorded so it is not
  silently treated as deterministic.

## Event-time drivers (MIDI hits)

| Entry | Disposition |
| --- | --- |
| `performance-correctness.spec.ts:57` | Scheduled audible strike time (`audible + 150`), not callback time. |
| `performance-correctness.spec.ts:169` | Predicted scheduled onset `target`. |
| `performance-correctness.spec.ts:189,229` | Future-dated stress hits (`now + 600 ms`); they are deliberately unmatched, so the lead changes no assertion but keeps delivery inside the scoring watermark under load. |
| `performance-correctness.spec.ts:334-335` | Future-dated dense-traffic hits (`now + 600 ms`), same reasoning. |
| `adaptive-handoff-dense.spec.ts:88` | Dispatch timestamp is required; `:210`, `:348`, `:525` pass the scheduled onset. |
| `adaptive-continuity.spec.ts:232` | Dispatch timestamp is required; the only dispatch passes `entry.performanceTime`. |
| `adaptive-wrong-instrument.spec.ts:91` | Dispatch timestamp is required; `:147-148` pass `entry.performanceTime`. |
| `adaptive-remediation-feedback-reset.spec.ts:146` | Dispatch timestamp is required; `:309` passes the scheduled onset plus the configured late offset. |
| `learning-path-announcement.spec.ts:131` | Dispatch timestamp is required; `:200` passes `entry.performanceTime`. |
| `precision-projection.spec.ts:27` | Dispatch timestamp is required; `:67` passes the scheduled audible time. |
| `midi-diagnostics-gating.spec.ts:145` | Deliberately implausible timestamp (year-≈2026 + 1.765e12 ms) to verify rejection, not a timing assertion. |
| `midi-devices.spec.ts`, `warm-up.spec.ts`, `player-profiles.spec.ts`, `presentation.spec.ts`, `results-input.spec.ts` | Hits are dispatched in the same task with no scheduled wait, so the timestamp only orders the event; the 32 ms delivery grace absorbs one event-loop turn. |
| `selection-library.spec.ts:154-192` | Keyboard calibration strikes scheduled against stubbed cue times. Calibration measures human timing by design; assertions are aggregate counts/offset sign, and the cue times are fixed inputs. |

## Threshold assertions

| Entry | Disposition |
| --- | --- |
| `performance-correctness.spec.ts:147` (was `correctedGap < 1000/60`) | Replaced by the scale-free `correctedGap < uncorrectedGap`, which fails when reconciliation is disabled or moves the origin the wrong way and bounds the residual to half the applied correction. |
| `performance-correctness.spec.ts:69` | 35 ms tolerance on `currentAudioBeat` versus an audible estimate derived from the scheduled audio time: an audio-clock comparison, not callback arrival. |
| `performance-correctness.spec.ts:258-260` | Scale-free: at least 10 playhead updates in 650 ms and a non-negative minimum delta. |
| `performance-correctness.spec.ts:344-346` | Compares rendered beat with the authoritative transport; no wall-clock budget. |
| `metronome-visuals.spec.ts` pulse/highlight | Scheduled-grid membership against every `data-scheduled-at` value / `lightAnimation.startTime`; off-beat arms fail. |
| `metronome-visuals.spec.ts:115,121` | Samples visibility relative to the animation's own `startTime` (+25 ms guard, +120 ms settle). Callback lateness can only move the sample later. |
| `bar-progress-footer.spec.ts:116` | Median update interval `< 45 ms`: a robust statistic that still separates the removed 10 Hz throttle (~100 ms) from the 30 Hz tick (~33 ms). |
| `adaptive-continuity.spec.ts:191,212` | Compares scheduled downbeat times from the click/reference schedule with the scheduled bar duration (45/60 ms tolerances). |
| `loops-repetition.spec.ts:168-169` | **Residual.** Retry cadence is observed from a DOM label mutation and bounded by a 250 ms wall-clock window around one 72 BPM 4/4 bar. A beat-domain replacement was attempted and rejected because the bar-repeat transport restarts at beat 0 for each retry (successive reads differ by 0); the window remains the available cadence measure. |
| `adaptive-handoff-dense.spec.ts:296,503` | Observation timestamps for when a status text appeared, compared with the attempt boundary using 3 s / 5 s bounds. |
| `adaptive-restart-scroll.spec.ts:137-149` | Keyboard hits driven from a wall-clock anchor. The spec makes no timing assertion (it records scroll/camera samples), so lateness cannot change its verdict. |

## Observation, deadline and setup timestamps

The remaining `performance.now()` uses record samples, compute timer delays, or enforce
timeouts. They do not decide a musical or scoring assertion, for example:
`adaptive-*-entry/count-in/learning-session` sample timestamps; `adaptive-handoff-dense`
wait/deadline helpers; `adaptive-remediation-feedback-reset` event log and 45 s guard;
`adaptive-restart-scroll` camera log; `bar-progress-footer` sample collection;
`calibration-ordinal` sample times and audio-clock modelling; `midi-*`, `player-profiles`,
`warm-up`, `presentation`, `results-input` device/setup events; `playhead-projection`
already asserts against the rAF timestamp that the product uses; `transport-metronome`
records scheduled versus observed times for diagnostics.

## Residual risks

- `loops-repetition.spec.ts:168-169` keeps a bounded wall-clock cadence window (see above).
- `selection-library.spec.ts` calibration strikes use keyboard events whose handling time is
  the measured quantity; extreme load can push a strike outside the matching window. This is
  the behaviour under test (aggregate calibration quality), not a musical-correctness check.
