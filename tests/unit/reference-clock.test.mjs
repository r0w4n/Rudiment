import assert from 'node:assert/strict';
import test from 'node:test';
import { referencePerformanceTime } from '../../web/js/reference-clock.mjs';

// Regression for issue #834: the reference schedule is projected from the
// run's one pinned performance origin. A correlation resample (for example
// the cold-start fallback-to-correlated switch) between notes must not move a
// later note relative to the origin or distort the tempo grid.
test('reference notes stay on the pinned origin grid across a clock resample', () => {
  const baseAudioTime = 10.0;
  const basePerformanceTime = 1_000;
  const beatSeconds = 0.5;
  const beats = [0, 1, 10, 13];
  const projected = beats.map((beat) =>
    referencePerformanceTime(baseAudioTime, basePerformanceTime, baseAudioTime + beat * beatSeconds),
  );
  assert.deepEqual(
    projected,
    beats.map((beat) => basePerformanceTime + beat * beatSeconds * 1000),
  );
});

test('a reference schedule time is monotonic in audio time and independent of the clock', () => {
  const first = referencePerformanceTime(4.0, 250, 4.5);
  const later = referencePerformanceTime(4.0, 250, 6.0);
  assert.equal(first, 750);
  assert.equal(later, 2250);
  assert.equal(later - first, 1500);
});
