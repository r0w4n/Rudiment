import assert from 'node:assert/strict';
import test from 'node:test';
import { beatState, clickAccented, clickGridBeats, clickLevel, normaliseClickMix } from '../../web/js/click-mix.mjs';

test('a missing mix keeps the current sound', () => {
  assert.deepEqual(normaliseClickMix(null), { accent: 1, main: 1, subdivisions: [1, 1, 1, 1, 1] });
  assert.equal(clickLevel(undefined, 0, false), 1);
  assert.equal(clickLevel(undefined, 3, false), 1);
  assert.equal(clickLevel(undefined, 0, true), 1);
});

test('click positions follow each exact bar grid, not a global interval (issue 781)', () => {
  // A 3/8 bar is 1.5 quarter notes, so a whole-quarter grid cannot tile it.
  // Each bar starts with its downbeat and then follows its own local steps:
  // 0, (1), 1.5, (2.5), 3, (4), 4.5, (5.5). Every downbeat is present and a
  // mid-bar step is never the first slot of a bar.
  assert.deepEqual(clickGridBeats(1.5, 1, 0, 6), [0, 1, 1.5, 2.5, 3, 4, 4.5, 5.5]);
  assert.deepEqual(clickGridBeats(1.5, 1, 1, 4), [1, 1.5, 2.5, 3]);
  // Subdivision steps stay inside their own bar's local grid.
  assert.deepEqual(clickGridBeats(1.5, 2, 0, 3), [0, 0.5, 1, 1.5, 2, 2.5]);
  // A whole-quarter meter keeps the established grid.
  assert.deepEqual(clickGridBeats(4, 1, 0, 8), [0, 1, 2, 3, 4, 5, 6, 7]);
  assert.equal(clickGridBeats(4, 4, 0, 4).length, 16);
  // Resume from inside a bar picks up that bar's remaining positions.
  assert.deepEqual(clickGridBeats(4, 2, 2.5, 6), [2.5, 3, 3.5, 4, 4.5, 5, 5.5]);
});

test('stored levels are clamped and non-finite values fall back', () => {
  assert.deepEqual(normaliseClickMix({ accent: 4, main: -1, subdivisions: [0.5, Number.NaN, 2] }), {
    accent: 1,
    main: 0,
    subdivisions: [0.5, 1, 1, 1, 1],
  });
});

test('exactly one role resolves per click, with the downbeat winning', () => {
  const mix = normaliseClickMix({ accent: 1, main: 0.8, subdivisions: [0.15, 0.4, 0.15, 0.2, 0.1] });
  assert.equal(clickLevel(mix, 0, true), 1);
  assert.equal(clickLevel(mix, 2, true), 1);
  // Beat 1 of a standard pattern is itself an accent; beat 2 is the plain
  // main pulse.
  assert.equal(clickLevel(mix, 0, false, 0), 1);
  assert.equal(clickLevel(mix, 0, false, 1), 0.8);
  // 1 e & a on a straight sixteenth grid.
  assert.equal(clickLevel(mix, 1, false), 0.15);
  assert.equal(clickLevel(mix, 2, false), 0.4);
  assert.equal(clickLevel(mix, 3, false), 0.15);
  assert.equal(clickLevel(mix, 4, false), 0.2);
  assert.equal(clickLevel(mix, 5, false), 0.1);
  // Out-of-range positions resolve through the last slot, never undefined.
  assert.equal(clickLevel(mix, 9, false), 0.1);
});

test('the beat pattern decides mute and accent roles per main beat', () => {
  // Empty pattern = standard: beat 1 accented, the rest normal.
  assert.equal(beatState('', 0), 'accent');
  assert.equal(beatState('', 2), 'normal');
  assert.equal(beatState('ANMA', 1), 'normal');
  assert.equal(beatState('ANMA', 2), 'muted');
  assert.equal(beatState('ANMA', 3), 'accent');
  // Beyond the stored pattern stays normal.
  assert.equal(beatState('ANMA', 9), 'normal');

  const mix = normaliseClickMix({ accent: 1, main: 0.8, subdivisions: [0.5, 0.4, 0.3, 0.2, 0.1] });
  // A muted beat silences its main click AND its subdivisions.
  assert.equal(clickLevel(mix, 0, false, 2, 'ANMA'), 0);
  assert.equal(clickLevel(mix, 1, false, 2, 'ANMA'), 0);
  // An accented main beat takes the accent level; its subdivisions do not.
  assert.equal(clickLevel(mix, 0, false, 3, 'ANMA'), 1);
  assert.equal(clickLevel(mix, 1, false, 3, 'ANMA'), 0.5);
  assert.equal(clickAccented(0, true, 3, 'ANMA'), true);
  assert.equal(clickAccented(0, false, 3, 'ANMA'), true);
  assert.equal(clickAccented(1, false, 3, 'ANMA'), false);
  assert.equal(clickAccented(0, false, 1, 'ANMA'), false);
  // An explicit Normal on beat 1 is honoured: the pattern owns the accent.
  assert.equal(clickLevel(mix, 0, true, 0, 'NANM'), 0.8);
  assert.equal(clickAccented(0, true, 0, 'NANM'), false);
  // A muted downbeat stays silent while the grid still marks it a downbeat.
  assert.equal(clickLevel(mix, 0, true, 0, 'MNNN'), 0);
  assert.equal(clickAccented(0, true, 0, 'MNNN'), false);
  // Trailing beats of a short stored pattern stay normal.
  assert.equal(beatState('A', 3), 'normal');
  // Preview uses beat 1 for the non-accented sample.
  assert.equal(clickLevel(mix, 0, false, 1, ''), 0.8);
});
