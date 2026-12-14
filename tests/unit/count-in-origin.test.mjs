import assert from 'node:assert/strict';
import test from 'node:test';
import {
  countInOriginAudioTime,
  countInOriginNeedsReprojection,
} from '../../web/js/count-in-origin.mjs';

test('a count-in tempo change reprojects for a selection starting after bar 0', () => {
  // The selected bars start at beat 8, so during the count-in the exercise
  // beat clamps to the offset and `rawBeat = offset + elapsed - countBeats`
  // is never negative. The pre-practice gate must follow transport progress
  // instead, or this supported launch never re-projects the first beat.
  const offset = 8;
  const countBeats = 4;
  const elapsedBeats = 2;
  assert.ok(offset + elapsedBeats - countBeats >= 0);
  assert.equal(
    countInOriginNeedsReprojection({ elapsedBeats, countBeats, adopted: false }),
    true
  );
});

test('count-in reprojection stops at the first practice beat and skips adopted runs', () => {
  assert.equal(
    countInOriginNeedsReprojection({ elapsedBeats: 3.999, countBeats: 4, adopted: false }),
    true
  );
  assert.equal(
    countInOriginNeedsReprojection({ elapsedBeats: 4, countBeats: 4, adopted: false }),
    false
  );
  assert.equal(
    countInOriginNeedsReprojection({ elapsedBeats: 5, countBeats: 4, adopted: false }),
    false
  );
  // A continuation successor adopts a running transport; its boundary origin
  // is authoritative and must not be re-projected as if a count-in were live.
  assert.equal(
    countInOriginNeedsReprojection({ elapsedBeats: 2, countBeats: 4, adopted: true }),
    false
  );
  assert.equal(
    countInOriginNeedsReprojection({ elapsedBeats: 0, countBeats: 0, adopted: false }),
    false
  );
});

test('the count-in origin is measured at the tempo change, not the audible instant', () => {
  // Halfway through a four-beat count-in at 60 BPM, doubling to 120. The
  // change takes effect one 100 ms look-ahead after the audible read, and
  // those 100 ms still elapse at the old tempo (0.1 beat).
  const lookAhead = 0.1;
  const oldBpm = 60;
  const newBpm = 120;
  const countBeats = 4;
  const audibleBeats = 2;
  const changeTime = 10;
  const transportBeatsAtChange = audibleBeats + (lookAhead * oldBpm) / 60;
  const origin = countInOriginAudioTime({
    changeTime,
    transportBeatsAtChange,
    countBeats,
    bpm: newBpm,
  });
  assert.equal(origin, changeTime + ((countBeats - transportBeatsAtChange) * 60) / newBpm);
  // The audible-instant projection used before this fix anchors the remaining
  // count at performance.now() and is early by the look-ahead share of the
  // tempo difference.
  const audibleProjection =
    changeTime - lookAhead + ((countBeats - audibleBeats) * 60) / newBpm;
  assert.ok(Math.abs(origin - audibleProjection - lookAhead * (1 - oldBpm / newBpm)) < 1e-9);
  assert.ok((origin - audibleProjection) * 1000 > 49.9);
});

test('a change that lands after the first practice beat does not move its origin', () => {
  assert.equal(
    countInOriginAudioTime({
      changeTime: 10,
      transportBeatsAtChange: 4.1,
      countBeats: 4,
      bpm: 120,
    }),
    null
  );
});
