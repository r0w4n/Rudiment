// History import/merge rules (issue 463, sequencing step 1).
//
// A completed performance is an immutable fact keyed by its session id, so
// importing another device's export is a union of those facts rather than a
// replacement of the local blob. When two files disagree about the same id the
// winner is chosen deterministically, which makes the merge idempotent and
// independent of import order - the same property the future sync event log
// needs.
//
// This module is deliberately free of IndexedDB and DOM access so the rules can
// be unit tested in Node; bridge.js performs the storage transaction.

/** Schema of the envelope future exports may use. Bare arrays are legacy v1. */
export const HISTORY_EXPORT_SCHEMA_VERSION = 1;
/** Newest per-session record format this build understands. */
export const SESSION_SCHEMA_VERSION = 1;
/** A corrupt or hostile file must not exhaust memory before validation. */
export const MAX_HISTORY_RECORDS = 100000;

const compareText = (left, right) => (left < right ? -1 : left > right ? 1 : 0);

/**
 * Canonical JSON with sorted object keys. Two records with the same data always
 * produce the same string, so it is safe as the final conflict tie-break.
 */
export function stableStringify(value) {
  if (value === undefined) return 'null';
  if (value === null || typeof value !== 'object') return JSON.stringify(value);
  if (Array.isArray(value)) return `[${value.map(stableStringify).join(',')}]`;
  const entries = Object.keys(value)
    .filter((key) => value[key] !== undefined)
    .sort()
    .map((key) => `${JSON.stringify(key)}:${stableStringify(value[key])}`);
  return `{${entries.join(',')}}`;
}

const detailCount = (record) => (record?.observed?.length ?? 0) + (record?.summary?.results?.length ?? 0);

/**
 * Total order over records sharing an id. Later completion wins, then the more
 * complete record, then canonical content. It never depends on which record is
 * "existing", so merge(a, b) === merge(b, a).
 */
export function compareSessionRecords(left, right) {
  // Order by the instant, not by the string (issue 775): "...00Z" sorts after
  // "...00.900Z" because 'Z' > '.', which made an older record win. Date.parse
  // handles missing fractions and explicit offsets; fall back to text only
  // when a timestamp is absent or unparsable.
  const leftTime = Date.parse(String(left?.endedAt ?? ''));
  const rightTime = Date.parse(String(right?.endedAt ?? ''));
  const ended =
    Number.isFinite(leftTime) && Number.isFinite(rightTime)
      ? Math.sign(leftTime - rightTime)
      : compareText(String(left?.endedAt ?? ''), String(right?.endedAt ?? ''));
  if (ended !== 0) return ended;
  const detail = detailCount(left) - detailCount(right);
  if (detail !== 0) return detail;
  return compareText(stableStringify(left), stableStringify(right));
}

/**
 * Decide the surviving copy of one session id.
 * Returns the winner plus whether storage needs to be written.
 */
export function mergeSessionRecord(existing, incoming) {
  if (!existing) return { record: incoming, action: 'added' };
  if (compareSessionRecords(existing, incoming) >= 0) {
    return { record: existing, action: 'unchanged' };
  }
  return { record: incoming, action: 'updated' };
}

const isObject = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);
const isFiniteNumber = (value) => typeof value === 'number' && Number.isFinite(value);

// Stored counts deserialise into Rust `usize` (u32 on wasm32) and `u8` fields,
// so anything wider than the target integer type is a write the reload would
// reject or truncate.
const U32_MAX = 0xffff_ffff;
const U8_MAX = 0xff;
const isBoundedCount = (value, max) => Number.isInteger(value) && value >= 0 && value <= max;
const isCount = (value) => isBoundedCount(value, U32_MAX);
const isU8 = (value) => isBoundedCount(value, U8_MAX);

const INPUT_MODES = new Set(['demo', 'midi']);
const APP_MODES = new Set(['practice', 'performance']);
const INPUT_SOURCES = new Set(['demo', 'midi']);
const INSTRUMENTS = new Set([
  'snare',
  'kick',
  'closed_hat',
  'open_hat',
  'pedal_hat',
  'ride',
  'crash',
  'tom',
  'tom1',
  'tom2',
  'tom3',
  'other_percussion',
  'unknown',
]);
const ARTICULATIONS = new Set([
  'unspecified',
  'center',
  'rim',
  'closed',
  'open',
  'pedal',
  'snare_wires_on',
  'snare_wires_off',
]);
const JUDGEMENTS = new Set(['perfect', 'good', 'on_time', 'early', 'late', 'missed', 'extra', 'wrong_instrument']);

function validateOptional(value, isValid, field, label) {
  if (value !== undefined && value !== null && !isValid(value)) {
    throw new Error(`${label} has an invalid ${field}.`);
  }
}

function validateOptionalNumber(value, field, label) {
  validateOptional(value, isFiniteNumber, field, label);
}

function validateHitResult(result, label) {
  if (!isObject(result)) {
    throw new Error(`${label} has an invalid session summary result.`);
  }
  if (!isFiniteNumber(result.window_ms)) {
    throw new Error(`${label} has an invalid session summary result (window_ms).`);
  }
  if (!INSTRUMENTS.has(result.instrument)) {
    throw new Error(`${label} has an invalid session summary result (instrument).`);
  }
  if (!JUDGEMENTS.has(result.judgement)) {
    throw new Error(`${label} has an invalid session summary result (judgement).`);
  }
  validateOptional(result.expected_id, (value) => typeof value === 'string', 'result expected_id', label);
  for (const field of ['expected_beat', 'expected_timestamp_ms', 'observed_ms', 'actual_timestamp_ms', 'error_ms']) {
    validateOptionalNumber(result[field], `result ${field}`, label);
  }
  validateOptional(result.midi_note, isU8, 'result midi_note', label);
  validateOptional(result.excellent, (value) => typeof value === 'boolean', 'result excellent', label);
  validateOptionalNumber(result.note_score, 'result note_score', label);
  validateOptional(result.missed, (value) => typeof value === 'boolean', 'result missed', label);
}

function validateObservedHit(hit, label) {
  if (!isObject(hit)) {
    throw new Error(`${label} has an invalid observed hit.`);
  }
  if (!isFiniteNumber(hit.timestamp_ms)) {
    throw new Error(`${label} has an invalid observed hit (timestamp_ms).`);
  }
  if (!INSTRUMENTS.has(hit.instrument)) {
    throw new Error(`${label} has an invalid observed hit (instrument).`);
  }
  validateOptional(hit.articulation, (value) => ARTICULATIONS.has(value), 'observed articulation', label);
  if (!isU8(hit.velocity)) {
    throw new Error(`${label} has an invalid observed hit (velocity).`);
  }
  if (!INPUT_SOURCES.has(hit.source)) {
    throw new Error(`${label} has an invalid observed hit (source).`);
  }
  validateOptional(hit.raw_note, isU8, 'observed raw_note', label);
  validateOptional(hit.raw_channel, isU8, 'observed raw_channel', label);
}

/**
 * Mirror of the fields `SessionSummary` requires when a stored record is
 * deserialised. A record that would be silently dropped on the next reload is
 * rejected here instead, while legacy records keep their serde defaults.
 */
function validateSessionSummary(summary, label) {
  if (!isObject(summary)) {
    throw new Error(`${label} has no session summary.`);
  }
  for (const field of ['matched', 'expected', 'missed', 'extras', 'wrong_instrument']) {
    if (!isCount(summary[field])) {
      throw new Error(`${label} has an incomplete session summary (${field}).`);
    }
  }
  if (typeof summary.scoring_version !== 'string') {
    throw new Error(`${label} has an incomplete session summary (scoring_version).`);
  }
  if (!Array.isArray(summary.results)) {
    throw new Error(`${label} has an invalid session summary results.`);
  }
  summary.results.forEach((result, index) => validateHitResult(result, `${label} (result ${index + 1})`));
  for (const field of ['score', 'mean_abs_error_ms', 'signed_mean_error_ms', 'timing_consistency_ms']) {
    validateOptionalNumber(summary[field], `session summary ${field}`, label);
  }
}

function validateAggregates(aggregates, label) {
  if (!isObject(aggregates)) {
    throw new Error(`${label} has invalid session aggregates.`);
  }
  for (const field of ['perfect', 'good', 'early', 'late']) {
    if (!isCount(aggregates[field])) {
      throw new Error(`${label} has invalid session aggregates (${field}).`);
    }
  }
  if (typeof aggregates.mastery !== 'boolean' || !isU8(aggregates.stars)) {
    throw new Error(`${label} has invalid session aggregates.`);
  }
}

function validateSessionRecord(record, index) {
  const label = `Record ${index + 1}`;
  if (!isObject(record)) {
    throw new Error(`${label} is not a session record.`);
  }
  if (typeof record.id !== 'string' || !record.id.trim()) {
    throw new Error(`${label} has no session id.`);
  }
  if (typeof record.endedAt !== 'string' || Number.isNaN(Date.parse(record.endedAt))) {
    throw new Error(`${label} has no valid completion time.`);
  }
  // `schemaVersion` and `mode` are serde defaults for legacy records; any
  // other required field must be present with the exact stored type.
  const version = record.schemaVersion === undefined ? 0 : record.schemaVersion;
  if (!Number.isInteger(version) || version < 0 || version > 255) {
    throw new Error(`${label} has an invalid session schema version.`);
  }
  if (version > SESSION_SCHEMA_VERSION) {
    throw new Error(
      `${label} uses session format ${version}, which this version of Rudiment does not understand. Update Rudiment and try again.`,
    );
  }
  if (typeof record.exerciseId !== 'string') {
    throw new Error(`${label} has no exercise id.`);
  }
  if (typeof record.exerciseTitle !== 'string') {
    throw new Error(`${label} has no exercise title.`);
  }
  if (record.exerciseHash !== undefined && typeof record.exerciseHash !== 'string') {
    throw new Error(`${label} has an invalid exercise hash.`);
  }
  if (!isFiniteNumber(record.bpm)) {
    throw new Error(`${label} has an invalid tempo.`);
  }
  if (!INPUT_MODES.has(record.inputMode)) {
    throw new Error(`${label} has an invalid input mode.`);
  }
  if (typeof record.scoringVersion !== 'string') {
    throw new Error(`${label} has no scoring version.`);
  }
  if (!isFiniteNumber(record.toleranceMs) || !isFiniteNumber(record.latencyMs)) {
    throw new Error(`${label} has invalid timing settings.`);
  }
  validateSessionSummary(record.summary, label);
  if (record.observed !== undefined) {
    if (!Array.isArray(record.observed)) {
      throw new Error(`${label} has invalid observed hits.`);
    }
    record.observed.forEach((hit, index) => validateObservedHit(hit, `${label} (observed ${index + 1})`));
  }
  if (record.aggregates !== undefined && record.aggregates !== null) {
    validateAggregates(record.aggregates, label);
  }
  if (record.mode !== undefined && !APP_MODES.has(record.mode)) {
    throw new Error(`${label} has an invalid practice mode.`);
  }
  // Schema-zero records predate the mode field. Keeping that legacy exception
  // for an explicitly tagged Practice record would grant false mastery credit.
  if (version === 0 && record.mode !== undefined) {
    throw new Error(`${label} has a practice mode in a legacy session.`);
  }
}

/**
 * Parse an exported history file. Accepts the current bare array and a
 * versioned `{schemaVersion, records}` envelope, validates every record before
 * anything is written, and collapses duplicate ids deterministically.
 */
export function parseHistoryExport(text) {
  let payload;
  try {
    payload = JSON.parse(text);
  } catch {
    throw new Error('This file is not valid JSON.');
  }

  let schemaVersion = HISTORY_EXPORT_SCHEMA_VERSION;
  let records;
  if (Array.isArray(payload)) {
    // Legacy/current export: a bare array of session records.
    records = payload;
  } else if (payload && typeof payload === 'object' && Array.isArray(payload.records)) {
    schemaVersion = payload.schemaVersion ?? HISTORY_EXPORT_SCHEMA_VERSION;
    if (!Number.isInteger(schemaVersion) || schemaVersion < 1) {
      throw new Error('This history file has an invalid schema version.');
    }
    if (schemaVersion > HISTORY_EXPORT_SCHEMA_VERSION) {
      throw new Error(
        `This history file uses schema version ${schemaVersion}, which this version of Rudiment does not understand. Update Rudiment and try again.`,
      );
    }
    records = payload.records;
  } else {
    throw new Error('This file does not contain Rudiment history.');
  }

  if (records.length > MAX_HISTORY_RECORDS) {
    throw new Error(`This history file has too many records (${records.length}).`);
  }

  const byId = new Map();
  records.forEach((record, index) => {
    validateSessionRecord(record, index);
    const existing = byId.get(record.id);
    if (!existing || compareSessionRecords(existing, record) < 0) byId.set(record.id, record);
  });
  return { schemaVersion, records: [...byId.values()] };
}
