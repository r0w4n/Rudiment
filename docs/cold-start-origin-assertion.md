# Cold-start origin assertion: sampling error and chosen bound (issue 394)

Follow-up to #347/#375 (the one-shot scoring-origin reconciliation) and to the
consolidated remediation programme #372. This records why the original 5 ms
bound in `tests/e2e/performance-correctness.spec.ts` ("cold-start scoring origin
is reconciled with the usable output clock") was marginal and what the
assertion measures now.

## Measured sampling error

The test models a cold start: `getOutputTimestamp()` is unusable until audio is
rendering, then reports the real 24 ms output latency. The playhead projection
is `now - currentAudioBeat()*60000/bpm`, compared with the stored scoring origin.

The original mock returned a **fresh** `performanceTime` on every
`getOutputTimestamp()` call. The production caller extrapolates from a pair it
believes is stable, so a fresh pair on every call quantises `outputTime()` to
the audio render quantum. Measured on the focused test at four workers:

| Configuration | Observed error |
| --- | --- |
| Fresh pair per call, 8 parallel repeats | origin − projection from −6.9 ms to +10.5 ms |
| Fresh pair per call, projection sampled on 8 consecutive frames | spread 7.9–11.5 ms between samples |
| Stable pair + one timestamp for both reads, 16 parallel repeats | −4.5e-13 ms to +4.5e-13 ms (floating point only) |
| Stable pair, 70 further parallel repeats | worst case 11.6 ms (audio-callback quantisation) |

The 5 ms bound was therefore below the measurement noise of the original
sampling method, which matches the CI failure at 5.259863945613233 ms.

## Change

- `web/js/bridge.js`: `currentAudioBeat(now)` accepts an optional timestamp
  (default `performance.now()`), so a caller can read the beat at exactly the
  timestamp it used for the projection. Default behaviour and every scoring
  path are unchanged; this is a diagnostic read only.
- `tests/e2e/performance-correctness.spec.ts`: the mock holds one
  `(contextTime, performanceTime)` pair between audio callbacks, as a real
  implementation does, and both the projection and the beat come from one
  `performance.now()`.

## Chosen bound

- `correctedGap < 1000/60` (one frame, 16.7 ms at 60 Hz) covers the measured
  worst case of 11.6 ms with margin and still rejects a grossly wrong origin.
- `correctedGap < uncorrectedGap` is scale-free: the correction must move the
  origin strictly closer to the playhead projection. With the correction
  disabled both gaps are equal, so this fails without relying on a tolerance.

No scoring tolerance or production timing behaviour changed.

## Validation

Run on the pinned snapshot with a fresh production build:

- `npx playwright test tests/e2e/performance-correctness.spec.ts -g 'cold-start scoring origin' --workers=4 --repeat-each=30 --retries=0` → **30 passed**.
- Same test with the reconciliation branch deliberately disabled → **2/2 failed** at the `originProvisional` poll, confirming the test still detects a missing reconciliation.
- `npm run typecheck` → passed.

The comprehensive browser, accessibility and performance gates remain with PR
CI; no physical MIDI, audio or display hardware was available.
