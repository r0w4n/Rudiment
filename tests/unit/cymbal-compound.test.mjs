import { test } from 'node:test';
import assert from 'node:assert/strict';
import { pitchForHit, instrumentMarkerLabel } from '../../web/js/notation-pitches.mjs';
import { createHighwayController, DEFAULT_HIGHWAY_LANES } from '../../web/js/highway-controller.mjs';
import { metronomeIndicator, metronomeStepIndex, metronomeSteps } from '../../web/js/metronome-lights.mjs';

function setup() {
  const updates = [];
  const controller = createHighwayController({
    initialize() {},
    update(model) {
      updates.push(model);
    },
    resize() {},
    dispose() {},
  });
  return { controller, latest: () => updates.at(-1) };
}

test('notation pitches distinguish cymbal voices and cover live-kit fallbacks', () => {
  assert.equal(pitchForHit({ note: 36, instrument: 'kick' }), 'f/4');
  assert.equal(pitchForHit({ note: 51, instrument: 'ride' }), 'f/5/x');
  assert.equal(pitchForHit({ note: 49, instrument: 'crash' }), 'a/5/x');
  assert.equal(pitchForHit({ note: 42, instrument: 'closed_hat' }), 'g/5/x');
  assert.equal(pitchForHit({ note: 46, instrument: 'open_hat' }), 'g/5/x');
  assert.equal(pitchForHit({ note: 44, instrument: 'pedal_hat' }), 'd/4/x');
  assert.notEqual(
    pitchForHit({ note: 42, instrument: 'closed_hat' }),
    pitchForHit({ note: 44, instrument: 'pedal_hat' }),
  );
  // Live classified hits without a GM note use the instrument fallback.
  assert.equal(pitchForHit({ instrument: 'ride' }), 'f/5/x');
  assert.equal(pitchForHit({ instrument: 'crash' }), 'a/5/x');
  assert.equal(pitchForHit({ instrument: 'pedal_hat' }), 'd/4/x');
  assert.equal(pitchForHit({ instrument: 'unknown' }), 'c/5/x');
  assert.equal(instrumentMarkerLabel('ride'), 'ride');
  assert.equal(instrumentMarkerLabel('pedal_hat'), 'pedal hi-hat');
  assert.equal(instrumentMarkerLabel('open_hat'), 'open hi-hat');
});

test('highway lanes place ride, crash and shared hi-hat voices explicitly and reject unsupported voices', () => {
  const { controller, latest } = setup();
  const hits = ['ride', 'crash', 'closed_hat', 'open_hat', 'pedal_hat', 'kick'].map((instrument, index) => ({
    id: `cym-${index}`,
    beat: index,
    source_bar: Math.floor(index / 4),
    instrument,
    articulation: index === 3 ? 'open' : index === 4 ? 'pedal' : 'unspecified',
    raw_duration_ticks: 120,
    hand: 'R',
    accent: index === 1,
    grace: false,
  }));
  controller.setExercise({ meter_numerator: 4, meter_denominator: 4, ticks_per_beat: 480, hits });
  const model = latest();
  const laneByInstrument = new Map(model.notes.map((note) => [note.instrument, note.lane]));
  assert.equal(laneByInstrument.get('ride'), 'ride');
  assert.equal(laneByInstrument.get('crash'), 'crash');
  assert.equal(laneByInstrument.get('closed_hat'), 'hi_hat');
  assert.equal(laneByInstrument.get('open_hat'), 'hi_hat');
  assert.equal(laneByInstrument.get('pedal_hat'), 'hi_hat');
  assert.equal(model.notes.find((note) => note.instrument === 'open_hat').articulation, 'open');
  assert.equal(model.notes.find((note) => note.instrument === 'pedal_hat').articulation, 'pedal');
  assert.deepEqual(
    DEFAULT_HIGHWAY_LANES.filter((lane) => ['hi_hat', 'ride', 'crash'].includes(lane.instrument)).map(
      (lane) => lane.label,
    ),
    ['HI-HAT', 'RIDE', 'CRASH'],
  );
  // Unsupported hardware/voice is reported explicitly instead of silently mapped.
  assert.throws(
    () =>
      controller.setExercise({
        meter_numerator: 4,
        meter_denominator: 4,
        ticks_per_beat: 480,
        hits: [{ id: 'x', beat: 0, source_bar: 0, instrument: 'cowbell', raw_duration_ticks: null, hand: 'R' }],
      }),
    /Highway does not support: cowbell/,
  );
});

test('6/8 highway projection has six eighths per bar and a two-bar loop boundary at beat 6', () => {
  const { controller, latest } = setup();
  const hits = [];
  for (let bar = 0; bar < 2; bar++) {
    for (let eighth = 0; eighth < 6; eighth++) {
      hits.push({
        id: `r-${bar}-${eighth}`,
        beat: bar * 3 + eighth / 2,
        source_bar: bar,
        instrument: 'ride',
        articulation: 'unspecified',
        raw_duration_ticks: 120,
        hand: 'R',
        accent: eighth === 0 || eighth === 3,
        grace: false,
      });
    }
  }
  controller.setExercise({ meter_numerator: 6, meter_denominator: 8, ticks_per_beat: 480, hits });
  controller.setTimeline([0, 1], 6);
  const model = latest();
  assert.ok(model.boundaries.some((boundary) => boundary.kind === 'beat' && boundary.position === 0.5));
  assert.ok(
    model.boundaries.some((boundary) => boundary.kind === 'bar' && boundary.bar === 2 && boundary.position === 3),
  );
  assert.equal(model.notes.filter((note) => note.sourceBar === 0).length, 6);
  assert.equal(model.notes.filter((note) => note.sourceBar === 1).length, 6);
  assert.equal(model.notes.find((note) => note.id === 'r-1-0').accent, true);
  assert.equal(model.notes.find((note) => note.id === 'r-1-3').accent, true);
  assert.equal(model.notes.find((note) => note.id === 'r-1-1').accent, false);
  controller.setPosition(5.5);
  assert.ok(latest().notes.some((note) => note.id === 'r-1-5' && note.position === 5.5));
  assert.equal(latest().timeline.endBeat, 6);
  controller.setPosition(6);
  assert.equal(latest().timeline.iteration, 1, 'playback wraps at the two-bar boundary');
});

test('6/8 metronome grid yields six eighth clicks per bar and wraps on the bar period', () => {
  // The bridge meter is quarter-note length (3 for 6/8); subdivision 2 is eighths.
  assert.equal(metronomeSteps(3, 2), 6);
  assert.equal(metronomeStepIndex(0, 3, 2), 0);
  assert.equal(metronomeStepIndex(4, 3, 2), 4);
  assert.equal(metronomeStepIndex(6, 3, 2), 0);
  assert.equal(metronomeStepIndex(-2, 3, 2), 4);
  assert.deepEqual(metronomeIndicator(0, 3, 2), { index: 0, group: 0, stepWithinBeat: 0, main: true });
  assert.deepEqual(metronomeIndicator(3, 3, 2), { index: 3, group: 1, stepWithinBeat: 1, main: false });
  assert.deepEqual(metronomeIndicator(4, 3, 2), { index: 4, group: 2, stepWithinBeat: 0, main: true });
  assert.deepEqual(metronomeIndicator(6, 3, 2), { index: 0, group: 0, stepWithinBeat: 0, main: true });
});
