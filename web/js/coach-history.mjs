// Compact, versioned Coach lesson outcomes. This is deliberately an aggregate
// contract: raw hit/result arrays are not accepted or persisted here.
export const COACH_LESSON_SCHEMA_VERSION = 1;
export const COACH_HISTORY_LIMIT = 100;
export const COACH_HISTORY_RETENTION_MS = 90 * 24 * 60 * 60 * 1000;
export const COACH_REMINDER_FRESHNESS_MS = 28 * 24 * 60 * 60 * 1000;

const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const isOptionalString = value => value === null || (typeof value === 'string' && value.length <= 256);
const isOptionalNumber = value => value === null || (typeof value === 'number' && Number.isFinite(value));
const isOptionalCount = value => value === null || (Number.isSafeInteger(value) && value >= 0);
const isOptionalBoolean = value => value === null || typeof value === 'boolean';
const isOptionalRevision = value => value === null
  || (typeof value === 'string' && value.length <= 256)
  || (Number.isSafeInteger(value) && value >= 0);
const fail = message => { throw new TypeError(`Invalid Coach lesson: ${message}`); };

function requireId(value, name) {
  if (typeof value !== 'string' || value.trim() !== value || value.length < 1 || value.length > 160) {
    fail(`${name} must be a stable non-empty string.`);
  }
  return value;
}

function requireRecord(value, name, fields) {
  if (!isObject(value)) fail(`${name} must be an object.`);
  for (const key of Object.keys(value)) {
    if (!fields.includes(key)) fail(`${name}.${key} is not part of the compact schema.`);
  }
  for (const key of fields) {
    if (!Object.hasOwn(value, key)) fail(`${name}.${key} must be explicit (use null when unknown).`);
  }
}

function validateTarget(value, name) {
  if (value === null) return null;
  requireRecord(value, name, ['bar', 'beat', 'voice']);
  if (!isOptionalCount(value.bar) || !isOptionalNumber(value.beat) || !isOptionalString(value.voice)) {
    fail(`${name} has an invalid bar, beat, or voice.`);
  }
  return { bar: value.bar, beat: value.beat, voice: value.voice };
}

function validateOutcome(value, name) {
  if (value === null) return null;
  requireRecord(value, name, [
    'status',
    'expected_count',
    'matched_count',
    'missed_count',
    'signed_movement_ms',
    'target_signed_error_ms',
    'spread_ms',
  ]);
  if (
    !isOptionalString(value.status)
    || !isOptionalCount(value.expected_count)
    || !isOptionalCount(value.matched_count)
    || !isOptionalCount(value.missed_count)
    || !isOptionalNumber(value.signed_movement_ms)
    || !isOptionalNumber(value.target_signed_error_ms)
    || !isOptionalNumber(value.spread_ms)
  ) fail(`${name} has invalid aggregate values.`);
  return { ...value };
}

/** Validate and copy one compact, versioned lesson record. */
export function normalizeCoachLesson(value) {
  requireRecord(value, 'record', [
    'schema_version',
    'lesson_id',
    'attempt_id',
    'profile_id',
    'history_epoch',
    'completed_at_ms',
    'day_id',
    'material',
    'tempo',
    'support',
    'input',
    'scoring',
    'evidence',
    'target',
    'intervention',
    'baseline',
    'focus',
    'retest',
  ]);
  if (value.schema_version !== COACH_LESSON_SCHEMA_VERSION) fail('unsupported schema version.');
  const lessonId = requireId(value.lesson_id, 'lesson_id');
  const attemptId = requireId(value.attempt_id, 'attempt_id');
  const profileId = requireId(value.profile_id, 'profile_id');
  if (!Number.isSafeInteger(value.history_epoch) || value.history_epoch < 0) fail('history_epoch must be a non-negative integer.');
  if (!Number.isSafeInteger(value.completed_at_ms) || value.completed_at_ms < 0) fail('completed_at_ms must be a non-negative integer.');
  if (!Number.isFinite(new Date(value.completed_at_ms).getTime())) fail('completed_at_ms is outside the supported date range.');
  if (value.day_id !== new Date(value.completed_at_ms).toISOString().slice(0, 10)) fail('day_id must match completed_at_ms in UTC.');

  requireRecord(value.material, 'material', ['exercise_id', 'content_hash', 'track', 'source_bars']);
  if (
    !isOptionalString(value.material.exercise_id)
    || !isOptionalString(value.material.content_hash)
    || !isOptionalCount(value.material.track)
    || !Array.isArray(value.material.source_bars)
    || value.material.source_bars.some(bar => !Number.isSafeInteger(bar) || bar < 0)
  ) fail('material identity or ordered source bars are invalid.');

  requireRecord(value.tempo, 'tempo', ['target_bpm', 'actual_bpm', 'tempo_map_hash']);
  if (
    !isOptionalNumber(value.tempo.target_bpm)
    || !isOptionalNumber(value.tempo.actual_bpm)
    || !isOptionalString(value.tempo.tempo_map_hash)
  ) fail('tempo context is invalid.');

  requireRecord(value.support, 'support', [
    'metronome',
    'subdivision',
    'support_state',
    'cue_state',
    'focused_eighth_click',
  ]);
  if (
    !isOptionalBoolean(value.support.metronome)
    || !isOptionalCount(value.support.subdivision)
    || !isOptionalString(value.support.support_state)
    || !isOptionalString(value.support.cue_state)
    || !isOptionalBoolean(value.support.focused_eighth_click)
  ) fail('support or cue context is invalid.');

  requireRecord(value.input, 'input', ['input_class', 'setup_revision']);
  if (!isOptionalString(value.input.input_class) || !isOptionalRevision(value.input.setup_revision)) {
    fail('input/setup context is invalid.');
  }

  requireRecord(value.scoring, 'scoring', ['version', 'window_version', 'windows']);
  if (!isOptionalString(value.scoring.version) || !isOptionalString(value.scoring.window_version)) {
    fail('scoring versions are invalid.');
  }
  requireRecord(value.scoring.windows, 'scoring.windows', ['excellent_ms', 'good_ms', 'match_ms']);
  if (Object.values(value.scoring.windows).some(window => !isOptionalNumber(window) || (window !== null && window < 0))) {
    fail('scoring windows are invalid.');
  }

  requireRecord(value.evidence, 'evidence', [
    'expected_count',
    'matched_count',
    'missed_count',
    'extra_count',
    'wrong_instrument_count',
    'on_time_count',
    'distinct_onset_count',
    'onset_span_ms',
    'signed_movement_ms',
    'spread_ms',
  ]);
  if (
    [
      value.evidence.expected_count,
      value.evidence.matched_count,
      value.evidence.missed_count,
      value.evidence.extra_count,
      value.evidence.wrong_instrument_count,
      value.evidence.on_time_count,
      value.evidence.distinct_onset_count,
    ].some(count => !isOptionalCount(count))
    || [
      value.evidence.onset_span_ms,
      value.evidence.signed_movement_ms,
      value.evidence.spread_ms,
    ].some(number => !isOptionalNumber(number))
    || [value.evidence.onset_span_ms, value.evidence.spread_ms].some(number => number !== null && number < 0)
  ) fail('scoring evidence aggregates are invalid.');

  if (!isOptionalString(value.intervention)) fail('intervention must be a compact identifier or null.');
  const baseline = validateOutcome(value.baseline, 'baseline');
  const retest = validateOutcome(value.retest, 'retest');
  const target = validateTarget(value.target, 'target');
  const focus = validateTarget(value.focus, 'focus');

  return {
    schema_version: COACH_LESSON_SCHEMA_VERSION,
    lesson_id: lessonId,
    attempt_id: attemptId,
    profile_id: profileId,
    history_epoch: value.history_epoch,
    completed_at_ms: value.completed_at_ms,
    day_id: value.day_id,
    material: {
      exercise_id: value.material.exercise_id,
      content_hash: value.material.content_hash,
      track: value.material.track,
      source_bars: [...value.material.source_bars],
    },
    tempo: { ...value.tempo },
    support: { ...value.support },
    input: { ...value.input },
    scoring: { ...value.scoring, windows: { ...value.scoring.windows } },
    evidence: { ...value.evidence },
    target,
    intervention: value.intervention,
    baseline,
    focus,
    retest,
  };
}

/** Keep the newest applicable compact outcomes within both storage bounds. */
export function retainCoachLessons(records, nowMs) {
  if (!Array.isArray(records) || !Number.isFinite(nowMs)) throw new TypeError('Coach retention requires records and a finite clock.');
  const cutoff = nowMs - COACH_HISTORY_RETENTION_MS;
  return records
    .filter(record => Number.isFinite(record?.completed_at_ms) && record.completed_at_ms >= cutoff)
    .sort((a, b) => b.completed_at_ms - a.completed_at_ms || a.lesson_id.localeCompare(b.lesson_id))
    .slice(0, COACH_HISTORY_LIMIT);
}

/** A lesson is reminder evidence only for a fresh, exact material selection. */
export function isFreshMatchingCoachLesson(lesson, material, nowMs) {
  if (!lesson || !material || !Number.isFinite(nowMs)) return false;
  const age = nowMs - lesson.completed_at_ms;
  if (age < 0 || age > COACH_REMINDER_FRESHNESS_MS) return false;
  return lesson.material.exercise_id !== null
    && lesson.material.exercise_id === material.exercise_id
    && lesson.material.content_hash !== null
    && lesson.material.content_hash === material.content_hash
    && lesson.material.track !== null
    && lesson.material.track === material.track
    && Array.isArray(material.source_bars)
    && lesson.material.source_bars.length === material.source_bars.length
    && lesson.material.source_bars.every((bar, index) => bar === material.source_bars[index]);
}

/** Decide idempotency and reject an older terminal callback for the same lesson. */
export function coachLessonWriteDisposition(existing, attemptLessonId, candidate) {
  if (attemptLessonId !== undefined && attemptLessonId !== null) {
    return attemptLessonId === candidate.lesson_id
      ? { kind: 'duplicate' }
      : { kind: 'attempt-conflict' };
  }
  if (existing?.attempt_id === candidate.attempt_id) return { kind: 'duplicate' };
  if (existing && existing.completed_at_ms >= candidate.completed_at_ms) return { kind: 'stale' };
  return { kind: 'save' };
}
