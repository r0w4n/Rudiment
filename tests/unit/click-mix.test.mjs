import assert from 'node:assert/strict';
import test from 'node:test';
import { clickLevel, normaliseClickMix } from '../../web/js/click-mix.mjs';

test('a missing mix keeps the current sound', () => {
  assert.deepEqual(normaliseClickMix(null), { accent: 1, main: 1, subdivisions: [1, 1, 1, 1, 1] });
  assert.equal(clickLevel(undefined, 0, false), 1);
  assert.equal(clickLevel(undefined, 3, false), 1);
  assert.equal(clickLevel(undefined, 0, true), 1);
});

test('stored levels are clamped and non-finite values fall back', () => {
  assert.deepEqual(
    normaliseClickMix({ accent: 4, main: -1, subdivisions: [0.5, Number.NaN, 2] }),
    { accent: 1, main: 0, subdivisions: [0.5, 1, 1, 1, 1] },
  );
});

test('exactly one role resolves per click, with the downbeat winning', () => {
  const mix = normaliseClickMix({ accent: 1, main: 0.8, subdivisions: [0.15, 0.4, 0.15, 0.2, 0.1] });
  assert.equal(clickLevel(mix, 0, true), 1);
  assert.equal(clickLevel(mix, 2, true), 1);
  assert.equal(clickLevel(mix, 0, false), 0.8);
  // 1 e & a on a straight sixteenth grid.
  assert.equal(clickLevel(mix, 1, false), 0.15);
  assert.equal(clickLevel(mix, 2, false), 0.4);
  assert.equal(clickLevel(mix, 3, false), 0.15);
  assert.equal(clickLevel(mix, 4, false), 0.2);
  assert.equal(clickLevel(mix, 5, false), 0.1);
  // Out-of-range positions resolve through the last slot, never undefined.
  assert.equal(clickLevel(mix, 9, false), 0.1);
});
