# Timing-sensitive browser test reliability

Investigation for issue #340. This document is investigation-only: no
production behaviour, test assertion, helper or workflow was changed. The two
reported failures were reproduced on a clean, freshly built checkout and are
attributed from measurements below; remediation is proposed, not implemented.

## Summary

Both reported failures reproduce under four-worker parallel load on this
checkout and pass in isolation and at two workers:

- **`adaptive-handoff-dense.spec.ts`** ("a low assessment defers the
  bar-practice scope change to the filler boundary") is a **test-harness
  timing defect**, not a scoring defect. The harness dispatches each simulated
  MIDI hit from a `requestAnimationFrame` poll and stamps it with the actual
  `performance.now()`. Under load, frames are serviced late, so a genuinely
  on-time intended hit is delivered late and is correctly scored as late. One
  late sixteenth turns `16/32` accurate (`50%`) into `15/32`
  (`46.875%`, displayed `47%`); two turn it into `44%`.
- **`rudiment.spec.ts`** ("past unplayed notes become missed while future notes
  stay neutral and the playhead interpolates continuously") fails on its
  embedded **real-time frame-pacing budget** (`median < 20 ms`,
  `p95 < 40 ms`), not on its playhead or judgement assertions. At four workers
  the measured median is `33.3–33.4 ms` (two display intervals) and p95 reaches
  `50 ms`; at two workers it passes. This is a load-dependent performance
  assertion, not evidence of a playhead interpolation defect.

The busy-wait/audio-clock change described from PR #299 is **not an
appropriate fix**: deriving the downbeat from the audio clock is directionally
sound, but a synchronous spin of up to ~120 ms blocks the page main thread for
several display frames and can delay transport scheduling, rendering and the
very clock the test depends on.

## Environment and revisions

| Item | Value |
| --- | --- |
| Repository checkout | `r0w4n/Rudiment`, pinned task snapshot |
| HEAD | `cec45ffc02c51b1595abad7d5d79a49ce91452fd` ("chore: start AI implementation for issue #340") |
| Clean base (parent) | `5bebf426651d3e35664716ddb675da433216740e` ("05 #128: Retire experimental Agentic Workflow definitions (#333)") |
| Working tree | clean before and after the investigation |
| OS / CPU | Linux x64, 4 vCPU, 15 GiB RAM |
| Node | 22.23.5 |
| Browser | Google Chrome 158.0.8127.88 (Playwright `desktop-chrome`, 1440×900) |
| Playwright | 1.65.0 |
| Rust / Trunk | 1.99.1 / 0.22.1 |
| Build | `npm run build` (fresh, release WASM); fingerprint verified by the Playwright server setup on every run |

The CI runner that produced the original reports and this machine are not the
same hardware, so absolute failure rates are environment-dependent. The
qualitative result (passes isolated, fails under four-way load) matched the
report.

## Method

- Built the production bundle once, then ran the existing tests unmodified
  with `npx playwright test ... --workers=<n> --repeat-each=<n>`.
- Isolated baseline: both target tests, one worker, three repetitions.
- Load: the same two tests together, four workers, four repetitions each
  (eight test instances, four running concurrently), and each test alone at
  four and two workers for attribution.
- For the adaptive dispatch, a temporary copy of the spec (since deleted) logged
  each intended target time, the time the downbeat was discovered and the
  actual dispatch time. No assertion was changed in the real spec.
- For frame pacing, a temporary blank-page spec (since deleted) sampled 40
  `requestAnimationFrame` intervals under the same four-worker load, to separate
  browser/runner scheduling from app-page work.
- All scratch output was written under `/tmp/opencode`; the checkout contains
  only this report.

## Reproduction results

Sample sizes are small and the counts are exact:

| Test | Workers | Repetitions | Result |
| --- | ---: | ---: | --- |
| Both target tests | 1 | 3 each (6 runs) | **6 passed** |
| Both target tests together | 4 | 4 each (8 runs) | **4 failed / 4 passed** — adaptive 2/4, playhead 2/4 |
| Playhead test alone | 4 | 4 | **3 failed / 1 passed** (median 33.4 ms; median 33.3 ms; p95 50 ms) |
| Playhead test alone | 2 | 4 | **4 passed** |
| Adaptive test alone | 2 | 4 | **4 passed** |
| Adaptive test alone | 4 (instrumented) | 4 | **2 failed / 2 passed** |
| Blank page, rAF only | 4 | 4 | **4 passed**, median and p95 `16.7 ms` |

Observed adaptive accuracy under load was `44%` and `47%` instead of `50%`.
Isolated runs never failed.

Elapsed isolated run: 52 s for six tests. Four-worker combined run: 33 s.

## Dispatch lateness measurements (adaptive test)

Four instrumented four-worker runs, in milliseconds. `detection` is
`detectedAt − first target`: it is already positive in every run, so the first
sixteenth is late before the rAF wait even starts.

| Run | Downbeat detection lateness | First-note dispatch lateness | Per-note lateness range | Max |
| --- | ---: | ---: | ---: | ---: |
| 1 | 24.1 | 24.1 | 2.8–33.0 | 63.3 (note 12) |
| 2 | 53.2 | 53.2 | 3.2–40.6 | 53.2 (note 0) |
| 3 | 36.5 | 36.5 | 0.2–39.9 | 39.9 (note 6) |
| 4 | 50.2 | 50.2 | 1.4–22.5 | 50.2 (note 0) |

Interpretation:

- The rAF poll can only run one frame after the target, so its minimum
  lateness is one frame interval. Under four-way load the app page's frame
  interval doubles to ~33 ms, and occasional frames are much worse.
- `clicks.find(click => click.beat === 0)` accepts a downbeat whose time may
  already be in the past. The measured 24–53 ms detection delay directly
  becomes first-note lateness.
- The harness dispatches with `performance.now()`, so the canonical scorer
  correctly sees a late hit. The 60 ms Good window is exceeded by one such hit
  in the `47%` case. The original CI trace reported 64–72 ms first-note
  lateness, which is consistent with this mechanism and worse than this
  machine's measurements.

No clock-domain mismatch was found: `metronomeClickSchedule` entries come from
`perfAt()` (audio-context time projected onto the `performance.now()` clock),
and the dispatch timestamp is `performance.now()` in the same domain. The
residual projection error documented in `docs/playhead-clock-projection.md`
(≈4–8.5 ms) is an order of magnitude smaller than the observed lateness.

## Frame-pacing measurements (playhead test)

The failing assertion is:

```ts
expect(frameStats.median).toBeLessThan(20);
expect(frameStats.p95).toBeLessThan(40);
```

At four workers the app page reports a median of `33.3–33.4 ms` (exactly two
16.7 ms display intervals) or a p95 of `50 ms`. A blank page sampled under the
same four-worker load stays at `16.7 ms` median/p95. So the runner and browser
can sustain 60 Hz when idle; the doubling comes from the app page's own
per-frame work while four practice sessions share four cores.

The playhead assertions that express the musical contract (monotonic
`data-x` progress, missed/future note states, pause/resume) are not what fails.
The failure is a CPU-capacity budget embedded in a correctness test. It is
therefore an unreliable test-infrastructure assumption, though the underlying
per-frame cost under oversubscription is real and could be studied separately
as a performance question.

## Confirmed causes and unresolved hypotheses

Confirmed:

1. rAF-gated dispatch plus actual-timestamp stamping turns scheduler lateness
   into scored late hits in `adaptive-handoff-dense.spec.ts`.
2. Downbeat discovery can occur after the first target, adding its full delay
   to the first note.
3. The playhead test's frame-interval thresholds fail only at higher worker
   counts; the same test passes at one and two workers, and the blank-page
   baseline is a clean 60 Hz.

Unresolved:

- The exact split of the app page's ~33 ms frame between notation rendering,
  audio scheduling, scoring/feedback and CPU oversubscription was not traced.
- Whether the original CI playhead failure and adaptive failure share a single
  root cause is not established. Both are load-sensitive, but the mechanisms
  measured here are different (dispatch lateness vs frame budget).
- Absolute failure rates on the GitHub runner cannot be derived from this
  machine; only the direction and mechanism are transferable.

## Assessment of the PR #299 busy-wait/audio-clock proposal

The PR is not available in this checkout (no remote), so this assesses the
change as described in the issue: an audio-clock-derived downbeat plus a
busy-wait loop of up to ~120 ms.

- **Audio-clock downbeat: sound in principle, mostly already available.** The
  existing `metronomeClickSchedule`/`referenceSchedule` entries are already
  audio-time-derived and projected into the performance clock. What is missing
  is not a better downbeat source but a guarantee that the chosen downbeat is
  in the future and a dispatch loop that does not round up to the next frame.
- **Busy-wait: reject.** A synchronous 120 ms block is ~7 display frames at
  60 Hz and ~3–4 at the loaded 33 ms cadence. While spinning, the page cannot
  run Tone's scheduling callbacks, the transport frame callback, rAF, scoring
  ticks or feedback rendering. It can therefore delay the clock it is trying
  to follow, produce missed transport ticks, and worsen the frame-pacing test.
  It also hides harness lateness instead of measuring it, so a regression in
  scheduling would become silent.
- A bounded hybrid wait (coarse timer, then a spin of at most a millisecond or
  two) can achieve sub-frame dispatch precision without multi-frame blocking.
  Any spin must be bounded and measured.

## Audit of related timing-sensitive patterns

- rAF-polled waits exist in `adaptive-handoff-dense.spec.ts` and
  `adaptive-count-in.spec.ts`; both stamp or trigger input at the resolved
  time.
- `adaptive-remediation-feedback-reset.spec.ts` already uses a better pattern:
  it pre-arms `setTimeout` callbacks from the reference schedule. It still
  stamps with `performance.now()`, so it can observe lateness, but it does not
  round every hit up to a frame.
- `rudiment.spec.ts` also embeds real-time bounds such as visual metronome
  pulse delay `< 40 ms`, and `playhead-projection.spec.ts` asserts callback
  delay p95 `< 10 ms`. These are similar environment-sensitive budgets.
- 40 `page.waitForTimeout` calls and 53 `requestAnimationFrame` uses exist in
  the e2e suite; not all are timing-sensitive, but the rAF-based input drivers
  are the highest-risk family.

## Priorities for remediation

1. **Shared, bounded input scheduler (P1).** One helper for simulated MIDI
   timing: require a downbeat strictly in the future (or wait for the next
   bar), sleep with `setTimeout` until a few milliseconds before the target,
   then finish with a bounded rAF/short spin. Assert a dispatch-lateness budget
   (for example p95 ≤ 10 ms) so a harness failure is reported as such rather
   than as a scoring mismatch. Replace the two rAF drivers with it.
2. **Keep timestamp semantics honest (P1).** Continue to stamp with the actual
   dispatch time for real-time integration coverage. If a deterministic scoring
   test needs an exactly on-time input, model it explicitly (stamp the intended
   target) in a separately named test with a documented rationale; do not
   silently make every test do that.
3. **Make the frame-pacing assertion load-aware (P2).** Either move real-time
   frame pacing to the performance suite with a budget derived from the same
   run's idle baseline, or assert a generous stall bound on the app page while
   keeping the playhead monotonicity/interpolation assertions strict. Do not
   simply raise `40` and `20` without a measured basis.
4. **Cap concurrency for timing-sensitive suites (P2).** The measurements
   support running them at two workers (both tests 4/4 at two workers, 2–3/4
   failures at four). A dedicated Playwright project with a pinned worker count
   is preferable to serial mode because it preserves cross-file isolation.
   Worker isolation is justified here only as concurrency limiting, not as a
   fix for the harness lateness.
5. **Deterministic coverage where possible (P3).** Use Playwright's clock for
   non-audio state transitions, and keep a smaller number of real-time tests for
   transport/audio integration. This preserves genuine real-time coverage while
   removing unrelated scheduling from the assertion.
6. **Separate follow-up in Central (P3).** Publishing an unverified test-only
   change and the subsequent unrelated timing failure belong to the Central
   remediation workflow, not this repository; no Central behaviour was changed
   here.

## Limitations

- No network or remote: the PR #299 diff and the original CI traces could not
  be re-inspected; the issue's quoted latencies are treated as reported
  evidence.
- Headless Chrome has no physical audio output; audible latency and real MIDI
  hardware behaviour are not validated here.
- The busy-wait was assessed from its described behaviour, not measured
  directly.
- Four-worker runs used `--repeat-each`, which creates contention but is not
  identical to the CI job's mix of many spec files.
- Sample sizes (3–4 repetitions per configuration) establish the mechanism and
  load dependence, not a precise failure probability.

## Reproduction commands used

```bash
npm run build
npx playwright test tests/e2e/adaptive-handoff-dense.spec.ts tests/e2e/rudiment.spec.ts \
  -g 'a low assessment defers|past unplayed notes become missed' \
  --workers=1 --repeat-each=3
npx playwright test tests/e2e/adaptive-handoff-dense.spec.ts tests/e2e/rudiment.spec.ts \
  -g 'a low assessment defers|past unplayed notes become missed' \
  --workers=4 --repeat-each=4 --output=/tmp/opencode/pw-parallel
```

The instrumented dispatch log and blank-page frame baseline were temporary
diagnostics, run in copies of the specs and deleted afterwards; their measured
values are recorded in the tables above.
