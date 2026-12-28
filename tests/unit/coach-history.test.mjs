import assert from 'node:assert/strict';
import test from 'node:test';
import {
  COACH_HISTORY_LIMIT,
  COACH_HISTORY_RETENTION_MS,
  COACH_LESSON_SCHEMA_VERSION,
  COACH_REMINDER_FRESHNESS_MS,
  coachLessonWriteDisposition,
  isFreshMatchingCoachLesson,
  normalizeCoachLesson,
  retainCoachLessons,
} from '../../web/js/coach-history.mjs';

const completedAt = Date.UTC(2026, 11, 20, 12);

function lesson(overrides = {}) {
  return {
    schema_version: COACH_LESSON_SCHEMA_VERSION,
    lesson_id: 'lesson-1',
    attempt_id: 'attempt-1',
    profile_id: 'single-user',
    history_epoch: 0,
    completed_at_ms: completedAt,
    day_id: '2026-12-20',
    material: {
      exercise_id: 'groove-1',
      content_hash: 'sha256:abc',
      track: 2,
      source_bars: [0, 4, 1],
    },
    tempo: { target_bpm: 80, actual_bpm: 76, tempo_map_hash: 'tempo-a' },
    support: { metronome: true, subdivision: 2, support_state: 'audible', cue_state: 'shown', focused_eighth_click: null },
    input: { input_class: 'midi', setup_revision: 'kit-a' },
    scoring: {
      version: 'v4',
      window_version: 'windows-2',
      windows: { excellent_ms: 20, good_ms: 45, match_ms: 90 },
    },
    evidence: {
      expected_count: 16,
      matched_count: 14,
      missed_count: 2,
      extra_count: 0,
      wrong_instrument_count: 0,
      on_time_count: 11,
      distinct_onset_count: 14,
      onset_span_ms: 7200,
      signed_movement_ms: -8.5,
      spread_ms: 5.25,
    },
    target: { bar: 4, beat: 2.5, voice: 'snare' },
    intervention: 'eighth-click',
    baseline: {
      status: 'observed',
      expected_count: 16,
      matched_count: 14,
      missed_count: 2,
      signed_movement_ms: -8.5,
      target_signed_error_ms: null,
      spread_ms: 5.25,
    },
    focus: { bar: 4, beat: 2.5, voice: 'snare' },
    retest: {
      status: 'unavailable',
      expected_count: null,
      matched_count: null,
      missed_count: null,
      signed_movement_ms: null,
      target_signed_error_ms: null,
      spread_ms: null,
    },
    ...overrides,
  };
}

test('normalizes a versioned aggregate while preserving ordered source bars', () => {
  const normalized = normalizeCoachLesson(lesson());
  assert.equal(normalized.schema_version, 1);
  assert.equal(normalized.lesson_id, 'lesson-1');
  assert.equal(normalized.attempt_id, 'attempt-1');
  assert.equal(normalized.day_id, '2026-12-20');
  assert.deepEqual(normalized.material.source_bars, [0, 4, 1]);
  assert.equal(normalized.evidence.signed_movement_ms, -8.5);
  assert.equal(normalized.evidence.spread_ms, 5.25);
});

test('requires explicit unknowns and rejects raw hit streams and obsolete versions', () => {
  const missingUnknown = lesson({
    tempo: { target_bpm: 80, actual_bpm: 76, tempo_map_hash: 'tempo-a', },
  });
  delete missingUnknown.input.setup_revision;
  assert.throws(() => normalizeCoachLesson(missingUnknown), /setup_revision must be explicit/);
  assert.throws(() => normalizeCoachLesson({ ...lesson(), observed: [{ timestamp_ms: 10 }] }), /not part of the compact schema/);
  assert.throws(() => normalizeCoachLesson(lesson({ schema_version: 0 })), /unsupported schema version/);
  assert.throws(() => normalizeCoachLesson(lesson({ evidence: { ...lesson().evidence, matched_count: 1.5 } })), /scoring evidence aggregates are invalid/);
});

test('retention keeps no more than 100 newest compact outcomes from the last 90 days', () => {
  const now = completedAt + COACH_HISTORY_RETENTION_MS;
  const records = Array.from({ length: COACH_HISTORY_LIMIT + 3 }, (_, index) => ({
    lesson_id: `lesson-${index}`,
    completed_at_ms: now - index,
  }));
  records.push({ lesson_id: 'expired', completed_at_ms: now - COACH_HISTORY_RETENTION_MS - 1 });
  const retained = retainCoachLessons(records, now);
  assert.equal(retained.length, COACH_HISTORY_LIMIT);
  assert.equal(retained[0].lesson_id, 'lesson-0');
  assert.ok(retained.every(record => record.lesson_id !== 'expired'));
});

test('reminder eligibility requires fresh exact material, ordered bars and non-future evidence', () => {
  const record = normalizeCoachLesson(lesson());
  const material = {
    exercise_id: 'groove-1',
    content_hash: 'sha256:abc',
    track: 2,
    source_bars: [0, 4, 1],
  };
  const now = completedAt + COACH_REMINDER_FRESHNESS_MS;
  assert.equal(isFreshMatchingCoachLesson(record, material, now), true);
  assert.equal(isFreshMatchingCoachLesson(record, { ...material, source_bars: [0, 1, 4] }, now), false);
  assert.equal(isFreshMatchingCoachLesson(record, { ...material, track: 1 }, now), false);
  assert.equal(isFreshMatchingCoachLesson(record, material, now + 1), false);
  assert.equal(isFreshMatchingCoachLesson(record, material, completedAt - 1), false);
  assert.equal(isFreshMatchingCoachLesson(record, material, completedAt + COACH_REMINDER_FRESHNESS_MS + 1), false);
});

test('write disposition deduplicates callbacks and rejects stale or conflicting attempts', () => {
  const candidate = normalizeCoachLesson(lesson());
  assert.deepEqual(coachLessonWriteDisposition(null, undefined, candidate), { kind: 'save' });
  assert.deepEqual(coachLessonWriteDisposition(candidate, undefined, candidate), { kind: 'duplicate' });
  assert.deepEqual(coachLessonWriteDisposition(null, 'another-lesson', candidate), { kind: 'attempt-conflict' });
  assert.deepEqual(
    coachLessonWriteDisposition(
      { ...candidate, attempt_id: 'attempt-newer', completed_at_ms: candidate.completed_at_ms + 1 },
      undefined,
      { ...candidate, attempt_id: 'attempt-older' },
    ),
    { kind: 'stale' },
  );
});
