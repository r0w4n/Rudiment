import assert from 'node:assert/strict';
import test from 'node:test';
import {
  isMetronomeMainBeat,
  metronomeIndicator,
  metronomeStepIndex,
  metronomeSteps,
} from '../../web/js/metronome-lights.mjs';

test('supported subdivisions produce one indicator per click in the bar', () => {
  assert.equal(metronomeSteps(4, 1), 4);
  assert.equal(metronomeSteps(4, 2), 8);
  assert.equal(metronomeSteps(4, 4), 16);
  // Ternary grids: eighth-note triplets (3) and sixteenth-note triplets (6).
  assert.equal(metronomeSteps(4, 3), 12);
  assert.equal(metronomeSteps(4, 6), 24);
  // The metre is not hard-coded to four beats.
  assert.equal(metronomeSteps(3, 2), 6);
  assert.equal(metronomeSteps(6, 4), 24);
  assert.equal(metronomeSteps(3, 6), 18);
  // Fractional bar lengths keep the wrap exact: 3/8 is 1.5 quarter notes.
  assert.equal(metronomeSteps(1.5, 4), 6);
  assert.equal(metronomeSteps(2.5, 4), 10);
  assert.equal(metronomeSteps(1.5, 3), 5);
});

test('indicator indexes wrap at the bar and through the count-in', () => {
  assert.equal(metronomeStepIndex(0, 4, 2), 0);
  assert.equal(metronomeStepIndex(7, 4, 2), 7);
  assert.equal(metronomeStepIndex(8, 4, 2), 0);
  assert.equal(metronomeStepIndex(9, 4, 2), 1);
  // Count-in steps are negative and belong to the preceding bar.
  assert.equal(metronomeStepIndex(-1, 4, 2), 7);
  assert.equal(metronomeStepIndex(-8, 4, 2), 0);
  assert.equal(metronomeStepIndex(-9, 4, 2), 7);
  // A 3/8 bar wraps after six sixteenth clicks, not eight.
  assert.equal(metronomeStepIndex(6, 1.5, 4), 0);
  assert.equal(metronomeStepIndex(-1, 1.5, 4), 5);
});

test('main beats are the first step of every group', () => {
  assert.equal(isMetronomeMainBeat(0, 2), true);
  assert.equal(isMetronomeMainBeat(1, 2), false);
  assert.equal(isMetronomeMainBeat(2, 2), true);
  // Negative count-in steps keep the same grouping.
  assert.equal(isMetronomeMainBeat(-2, 2), true);
  assert.equal(isMetronomeMainBeat(-1, 2), false);
});

test('a step maps to its group, position within the beat and accent role', () => {
  assert.deepEqual(metronomeIndicator(0, 4, 4), { index: 0, group: 0, stepWithinBeat: 0, main: true });
  assert.deepEqual(metronomeIndicator(2, 4, 4), { index: 2, group: 0, stepWithinBeat: 2, main: false });
  assert.deepEqual(metronomeIndicator(4, 4, 4), { index: 4, group: 1, stepWithinBeat: 0, main: true });
  assert.deepEqual(metronomeIndicator(15, 4, 4), { index: 15, group: 3, stepWithinBeat: 3, main: false });
  assert.deepEqual(metronomeIndicator(16, 4, 4), { index: 0, group: 0, stepWithinBeat: 0, main: true });
  // Triplet and sextuplet grids keep the same grouping rule.
  assert.deepEqual(metronomeIndicator(3, 4, 3), { index: 3, group: 1, stepWithinBeat: 0, main: true });
  assert.deepEqual(metronomeIndicator(1, 4, 3), { index: 1, group: 0, stepWithinBeat: 1, main: false });
  assert.deepEqual(metronomeIndicator(5, 4, 6), { index: 5, group: 0, stepWithinBeat: 5, main: false });
  assert.deepEqual(metronomeIndicator(6, 4, 6), { index: 6, group: 1, stepWithinBeat: 0, main: true });
});

test('consecutive clicks advance one indicator at a time', () => {
  for (const [meter, subdivision] of [[4, 1], [4, 2], [4, 3], [4, 4], [4, 6], [3, 2], [3, 6]]) {
    const total = metronomeSteps(meter, subdivision);
    let previous = metronomeStepIndex(0, meter, subdivision);
    for (let step = 1; step < total * 2; step++) {
      const current = metronomeStepIndex(step, meter, subdivision);
      assert.equal(current, (previous + 1) % total, `step ${step} of ${meter}/${subdivision}`);
      previous = current;
    }
  }
});
