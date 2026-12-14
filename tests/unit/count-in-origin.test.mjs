import assert from 'node:assert/strict';
import test from 'node:test';
import { countInOriginAudioTime } from '../../web/js/count-in-origin.mjs';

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
