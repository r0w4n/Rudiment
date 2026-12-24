import assert from 'node:assert/strict';
import test from 'node:test';
import {
  GAP_MAX_BARS,
  executedBarOf,
  gapActive,
  gapClickScale,
  gapPhase,
  gapUnsupported,
  normaliseGap,
} from '../../web/js/gap-click.mjs';

const gap = (audible, quiet, volume = 0.25, hideVisual = false, enabled = true) =>
  normaliseGap({ audibleBars: audible, quietBars: quiet, quietVolume: volume, hideVisual, enabled });

test('normalising a stored or launch gap clamps it into a schedulable cycle', () => {
  // Missing fields keep today's continuous click (disabled cycle).
  assert.deepEqual(normaliseGap(null), {
    audibleBars: 1, quietBars: 0, quietVolume: 0, hideVisual: false, barOrigin: 0, enabled: false,
  });
  // The enabled flag is carried explicitly: an explicitly disabled cycle
  // with saved counts stays disabled (the round-2 regression this pins).
  assert.equal(gap(4, 2, 0.25, false, false).quietBars, 2);
  assert.equal(gapActive(gap(4, 2, 0.25, false, false)), false);
  assert.equal(gapActive(gap(4, 2)), true);
  assert.equal(gapActive(normaliseGap({ audibleBars: 4, quietBars: 2 })), false);
  assert.deepEqual(normaliseGap({}), normaliseGap(null));
  assert.deepEqual(normaliseGap({ quietBars: 0 }), normaliseGap(null));
  assert.equal(normaliseGap({ audibleBars: 200, quietBars: 200 }).audibleBars, GAP_MAX_BARS);
  assert.equal(normaliseGap({ audibleBars: 4, quietBars: 200 }).quietBars, GAP_MAX_BARS);
  // A non-finite volume is fully silent, never an overdriven click.
  assert.equal(gap(4, 2, Number.NaN).quietVolume, 0);
  assert.equal(gap(4, 2, 2).quietVolume, 1);
  assert.equal(gap(4, 2, -1).quietVolume, 0);
  assert.equal(gap(4, 2).audibleBars, 4);
  assert.equal(gap(0, 2).audibleBars, 1);
  // A resume/relaunch shift is carried, not discarded; non-finite and
  // negative shifts stay at zero.
  assert.equal(normaliseGap({ audibleBars: 2, quietBars: 2, barOrigin: 7 }).barOrigin, 7);
  assert.equal(normaliseGap({ audibleBars: 2, quietBars: 2, barOrigin: Number.POSITIVE_INFINITY }).barOrigin, 0);
  assert.equal(normaliseGap({ audibleBars: 2, quietBars: 2, barOrigin: -3 }).barOrigin, 0);
  assert.equal(normaliseGap({ audibleBars: 2, quietBars: 2, barOrigin: 2.7 }).barOrigin, 3);
});

test('the cycle phase is a function of executed bars, not wall clock', () => {
  const cycle = gap(4, 2);
  assert.equal(gapPhase(cycle, 0), 'audible');
  assert.equal(gapPhase(cycle, 3), 'audible');
  assert.equal(gapPhase(cycle, 4), 'quiet');
  assert.equal(gapPhase(cycle, 5), 'quiet');
  // Loop repetitions and non-contiguous selections continue the cycle.
  assert.equal(gapPhase(cycle, 6), 'audible');
  assert.equal(gapPhase(cycle, 12), 'audible');
  // A carried origin (resume, repeat retries, continuous chunks) shifts the
  // phase: with 6 bars already performed in a 4/2 cycle, the new attempt's
  // timeline bar 4 is the 11th executed bar (10 % 6 = 4) -> quiet, and bar 6
  // is the 13th (12 % 6 = 0) -> audible again.
  assert.equal(gapPhase(normaliseGap({ audibleBars: 4, quietBars: 2, enabled: true, barOrigin: 6 }), 0), 'audible');
  assert.equal(gapPhase(normaliseGap({ audibleBars: 4, quietBars: 2, enabled: true, barOrigin: 6 }), 4), 'quiet');
  assert.equal(gapPhase(normaliseGap({ audibleBars: 4, quietBars: 2, enabled: true, barOrigin: 6 }), 6), 'audible');
  // A disabled cycle and an inactive gap are always audible.
  assert.equal(gapPhase(gap(4, 0), 5), null);
  assert.equal(gapPhase(null, 5), null);
  // Count-in beats project before the exercise axis and never enter the
  // cycle: the count-in remains the normal timing reference.
  assert.equal(gapPhase(cycle, -1), null);
  assert.equal(gapPhase(cycle, -8), null);
});

test('the click scale applies only inside quiet bars', () => {
  const cycle = gap(4, 2, 0.25);
  assert.equal(gapClickScale(cycle, 0), 1);
  assert.equal(gapClickScale(cycle, 4), 0.25);
  assert.equal(gapClickScale(cycle, 5), 0.25);
  assert.equal(gapClickScale(cycle, 6), 1);
  // Fully silent quiet bars scale to zero; the audio layer resolves one
  // level per click, so pattern muting (level 0) is never re-introduced.
  assert.equal(gapClickScale(gap(2, 2, 0), 2), 0);
  assert.equal(gapClickScale(gap(4, 0), 4), 1);
});

test('fully unsupported timing is a distinct configuration from quiet audio', () => {
  // Silent quiet bars are only unsupported timing when their visual cues are
  // also hidden; quiet-audio practice with visible cues is not unsupported.
  assert.equal(gapUnsupported(gap(2, 2, 0, false)), false);
  assert.equal(gapUnsupported(gap(2, 2, 0.05, true)), false);
  assert.equal(gapUnsupported(gap(2, 0, 0, true)), false);
  assert.equal(gapUnsupported(gap(2, 2, 0, true)), true);
});

test('executed bars count transport-axis bars from the first practice beat', () => {
  assert.equal(executedBarOf(0, 0, 4), 0);
  assert.equal(executedBarOf(3.9, 0, 4), 0);
  assert.equal(executedBarOf(4, 0, 4), 1);
  // A mid-selection start (offset) counts bars from that beat.
  assert.equal(executedBarOf(20, 16, 4), 1);
  // Loop repetitions keep counting on the expanded axis.
  assert.equal(executedBarOf(32, 0, 4), 8);
  // Count-in beats project before the axis.
  assert.equal(executedBarOf(-4, 0, 4), -1);
  // Unusable inputs stay unusable rather than guessing bar zero.
  assert.equal(executedBarOf(Number.NaN, 0, 4), null);
  assert.equal(executedBarOf(4, 0, 0), null);
  assert.equal(executedBarOf(4, 0, Number.NaN), null);
});

