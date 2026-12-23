# Browser-spec timing inventory

Scope: every `tests/e2e/*.spec.ts` (and the shared `fixtures.ts`) after the issue #461
spec split. Re-run the audit command below after editing a spec; this file records the
disposition of each wall-clock construct, not a promise that future code keeps it.

## Method

```bash
grep -rnE "performance\.now\(\)|waitForTimeout|setTimeout|requestAnimationFrame|toBe(Less|Greater)Than" \
  tests/e2e --include='*.ts'
```

Each hit is classified as one of:

- **Scheduled event time** - the MIDI/animation event timestamp comes from the transport
  or animation schedule (`performanceTime`, `data-scheduled-at`, `animation.startTime`).
- **Timeline / scale-free assertion** - the assertion compares authoritative values
  (beats, monotonicity, a correction against its own residual, robust statistics)
  rather than callback arrival.
- **Driver wait** - `setTimeout`/`rAF` waits until an authoritative target time or a DOM
  state; lateness delays the wait but does not change the dispatched timestamp.
- **Observation / deadline** - a wall-clock value is recorded for diagnostics, used to
  bound a poll, or enforced as a test timeout. It does not decide a musical assertion.
- **Residual / by design** - still wall-clock based, with the reason it cannot be
  expressed in the musical domain (or why the wall clock is the quantity under test).

New browser tests must use the first three categories. See the "Deterministic
browser-test drivers" section of `TESTING.md`.

## Simulated MIDI event timestamps

The standard pattern is a dispatch helper whose timestamp is **required** (no
`= performance.now()` default), so a caller cannot silently stamp a late callback as
the strike time.

| Spec | Disposition |
| --- | --- |
| `adaptive-continuity.spec.ts` | Dispatch timestamp is required; the hit driver passes `entry.performanceTime` from the metronome/reference schedule. |
| `adaptive-handoff-dense.spec.ts` | Dispatch timestamp is required; attempted notes pass their scheduled onset. Deliberate late hits pass `onset + 45` ms. Wait loops compare `performance.now()` with scheduled targets, and status/camera samples are observation only. The dense driver is armed before the Start click so it always anchors the run's first scheduled downbeat (the ~100 ms scheduling lookahead is shorter than a load-delayed post-Start dispatch, #634); its judgement recorder freezes a coherent snapshot and disconnects when the advance is announced, so the unplayed successor cannot pollute the record. The dispatch log, offender trace and origin samples are failure-only diagnostics. |
| `adaptive-remediation-feedback-reset.spec.ts` | Dispatch timestamp is required; hits are scheduled with `setTimeout` at the reference onset plus the configured late offset. The 45 s guard and event log are observation. |
| `adaptive-wrong-instrument.spec.ts` | Dispatch timestamp is required; due schedule entries are dispatched at `entry.performanceTime` (snare and wrong instrument at the same onset). |
| `learning-path-announcement.spec.ts` | Dispatch timestamp is required; due entries are dispatched at `entry.performanceTime`. |
| `precision-projection.spec.ts` | Dispatch timestamp is required; the caller passes the scheduled audible time. |
| `performance-correctness.spec.ts` | Audible strike and predicted future onset are scheduled timestamps; stress hits are future-dated (`now + 600 ms`) so delivery lateness cannot push them past the scoring watermark. They are deliberately unmatched, so no assertion depends on the lead. |
| `midi-diagnostics-gating.spec.ts` | Deliberately implausible timestamp to verify rejection; it is the input under test. |
| `results-input.spec.ts`, `presentation.spec.ts`, `midi-devices.spec.ts`, `warm-up.spec.ts`, `player-profiles.spec.ts` | Hits are dispatched in the same task with no scheduled wait, so the timestamp only orders the event; the 32 ms delivery grace absorbs one event-loop turn. |
| `selection-library.spec.ts`, `calibration-ordinal.spec.ts` | Calibration strikes are keyboard events whose handling time is the measured quantity. Cue times are fixed inputs and assertions are aggregate counts/offset sign/ordinal monotonicity, not a single strike's latency. |
| `adaptive-restart-scroll.spec.ts` | Keyboard hits are anchored to a wall-clock start. The spec asserts camera/scroll samples, not hit timing, but it is listed as residual because a heavily delayed hit could in principle miss. |

## Animation and cadence assertions

| Spec | Disposition |
| --- | --- |
| `metronome-visuals.spec.ts` | Pulse/highlight arming asserts membership of every recorded `data-scheduled-at` / `lightAnimation.startTime` in the scheduled beat grid modulo the grid period (0.5 ms tolerance for independent double conversions; an off-beat arm is at least a subdivision away). Visibility samples are taken relative to the animation's own `startTime`, so callback lateness can only move a sample later. Count-in seams use scheduled transport times. |
| `bar-progress-footer.spec.ts` | The progress-line cadence is measured in the musical domain: distinct-value updates per transport beat must exceed 1.5x the removed 10 Hz throttle rate (`10 * 60 / bpm`). A starved frame slows the beat span and the update count together; a real throttle does not. |
| `performance-correctness.cold-start` | The origin/projection comparison is sampled with one `performance.now()` feeding both values. The one-frame bound is retained, and a stricter bound requires the residual to be less than half the applied correction (so it fails if reconciliation is disabled or overshoots). |
| `playhead-projection.spec.ts` | Asserts against the rAF timestamp the product itself uses, compares projection errors to the audio-timeline basis, and uses p95/max rather than a single frame. |
| `presentation.spec.ts` | Waits settle an action; assertions are in beats/positions with explicit musical tolerances. |
| `playhead-diagnostics.spec.ts`, `notation-playhead.spec.ts` | Waits settle rendering; assertions compare beat/position samples, not frame arrival. |

## Waits, observation timestamps and deadlines

These uses do not decide a musical assertion. They wait for a DOM/audio state, collect
samples, or bound a poll:

`adaptive-bar-practice-entry` (beat-log `t`, and a negative "no further run started"
window), `adaptive-count-in` (beat-log `t` and a least-squares rate over authoritative
beats with a ±6% tempo tolerance), `adaptive-learning-session` (rAF status samples),
`adaptive-remediation-focus`, `adaptive-session-modes`, `adaptive-reset`,
`calibration-ordinal` (audio-clock modelling and settling waits),
`feedback-audio`, `keyboard-kit`, `loops-repetition`, `metronome-default-tempo`,
`metronome-tempo-display`, `metronome-visuals`, `midi-devices`, `player-profiles`,
`playhead-diagnostics`, `practice-workspace`, `presentation`, `results-input`,
`selection-library`, `transport-metronome`, `wake-lock`, `warm-up`, and
`server-setup.ts` (server startup retry).

## Residual risks

- `loops-repetition.spec.ts` "bar retries stay on tempo": retry cadence is observed from
  a DOM label mutation and bounded by a 250 ms window around one 72 BPM 4/4 bar. A
  beat-domain replacement is not available because the bar-repeat transport restarts at
  beat 0 for each retry (successive reads differ by 0); the window is the available
  cadence measure, not a scoring tolerance.
- `adaptive-restart-scroll.spec.ts`: see the keyboard driver note above. Its assertions
  are about scroll/camera stability, so hit lateness cannot change the verdict unless it
  prevents the attempt from progressing at all.
- Calibration specs measure human-scale input timing by design; their assertions remain
  aggregate so one late strike cannot flip them.
