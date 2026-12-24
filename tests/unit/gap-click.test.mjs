import assert from 'node:assert/strict';
import test from 'node:test';
import {
  GAP_MAX_BARS,
  executedBarOf,
  gapClickScale,
  gapPhase,
  gapSuppressesJudgement,
  gapUnsupported,
  normaliseGap,
} from '../../web/js/gap-click.mjs';

const gap = (audible, quiet, volume = 0.25, hideVisual = false) =>
  normaliseGap({ audibleBars: audible, quietBars: quiet, quietVolume: volume, hideVisual });

test('normalising a stored or launch gap clamps it into a schedulable cycle', () => {
  // Missing fields keep today's continuous click (disabled cycle).
  assert.deepEqual(normaliseGap(null), {
    audibleBars: 1, quietBars: 0, quietVolume: 0, hideVisual: false, barOrigin: 0,
  });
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
  assert.equal(gapPhase(normaliseGap({ audibleBars: 4, quietBars: 2, barOrigin: 6 }), 0), 'audible');
  assert.equal(gapPhase(normaliseGap({ audibleBars: 4, quietBars: 2, barOrigin: 6 }), 4), 'quiet');
  assert.equal(gapPhase(normaliseGap({ audibleBars: 4, quietBars: 2, barOrigin: 6 }), 6), 'audible');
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

test('quiet-bar feedback suppression maps display positions to executed bars', () => {
  // A non-contiguous selection of bars 2 and 5 in 4/4. Display positions
  // live on the notation axis (bar index times bar length); executed bars
  // are counted from the first pass, which is the session's first bar.
  const context = { bars: [2, 5], barBeats: 4 };
  const cycle = gap(2, 2, 0, true);
  const entry = (iteration, expected, actual) => ({ iteration, expected_beat: expected, actual_beat: actual });
  // Bar 2's span with no iteration: executed bar 0 of the pass -> audible.
  assert.equal(gapSuppressesJudgement(cycle, context, entry(0, 8.5, 8.5)), false);
  // Bar 5's span, second pass: executed 1*2+1 = 3 -> quiet, suppressed.
  assert.equal(gapSuppressesJudgement(cycle, context, entry(1, 20.5, 20.5)), true);
  // The same display position on the fourth executed bar is audible again.
  assert.equal(gapSuppressesJudgement(cycle, context, entry(2, 8.5, 8.5)), false);
  // Unmatched strikes have no expected position; the actual one decides.
  assert.equal(gapSuppressesJudgement(cycle, context, entry(1, null, 20.5)), true);
  // Unknown positions stay visible rather than guessed.
  assert.equal(gapSuppressesJudgement(cycle, context, entry(0, null, null)), false);
  assert.equal(gapSuppressesJudgement(cycle, context, entry(0, 14, 14)), false);
  // The suppression option is independent: quiet audio with visible cues
  // keeps its feedback, and a disabled cycle never suppresses.
  assert.equal(gapSuppressesJudgement(gap(2, 2, 0, false), context, entry(1, 20.5, 20.5)), false);
  assert.equal(gapSuppressesJudgement(gap(2, 0, 0, true), context, entry(1, 20.5, 20.5)), false);
  // Missing context (a run without the gap context) keeps everything.
  assert.equal(gapSuppressesJudgement(cycle, { bars: null, barBeats: 4 }, entry(1, 20.5, 20.5)), false);

  // Nonzero iteration across a later pass: 4-bar selection, 2/2 cycle.
  // Iteration 2, local bar 1 => executed 9 => 9%4=1 (audible). Local bar 2 => 10 => quiet.
  const fourBars = { bars: [0, 1, 2, 3], barBeats: 4 };
  assert.equal(gapSuppressesJudgement(cycle, fourBars, entry(2, 4.5, 4.5)), false);
  assert.equal(gapSuppressesJudgement(cycle, fourBars, entry(2, 8.5, 8.5)), true);
  // hideVisual off means no suppression even in a quiet bar.
  assert.equal(gapSuppressesJudgement(gap(2, 2, 0, false), fourBars, entry(2, 8.5, 8.5)), false);
});
