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

/**
 * Union immutable facts keyed by id, keeping the greater value under a total
 * order. This is the merge primitive shared by JSON import and the sync event
 * log (sync-events.mjs), so both models collapse duplicates and resolve
 * conflicts in exactly the same way: commutatively, associatively and
 * idempotently.
 */
export function mergeFactsById(facts, compare) {
  const byId = new Map();
  for (const fact of facts) {
    const existing = byId.get(fact.id);
    if (!existing || compare(existing, fact) < 0) byId.set(fact.id, fact);
  }
  return byId;
}

const detailCount = (record) =>
  (record?.observed?.length ?? 0) + (record?.summary?.results?.length ?? 0);

/**
 * Total order over records sharing an id. Later completion wins, then the more
 * complete record, then canonical content. It never depends on which record is
 * "existing", so merge(a, b) === merge(b, a).
 */
export function compareSessionRecords(left, right) {
  const ended = compareText(String(left?.endedAt ?? ''), String(right?.endedAt ?? ''));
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

function validateSessionRecord(record, index) {
  const label = `Record ${index + 1}`;
  if (!record || typeof record !== 'object' || Array.isArray(record)) {
    throw new Error(`${label} is not a session record.`);
  }
  if (typeof record.id !== 'string' || !record.id.trim()) {
    throw new Error(`${label} has no session id.`);
  }
  if (typeof record.endedAt !== 'string' || Number.isNaN(Date.parse(record.endedAt))) {
    throw new Error(`${label} has no valid completion time.`);
  }
  if (!record.summary || typeof record.summary !== 'object' || Array.isArray(record.summary)) {
    throw new Error(`${label} has no session summary.`);
  }
  const version = record.schemaVersion ?? 0;
  if (!Number.isInteger(version) || version < 0) {
    throw new Error(`${label} has an invalid session schema version.`);
  }
  if (version > SESSION_SCHEMA_VERSION) {
    throw new Error(
      `${label} uses session format ${version}, which this version of Rudiment does not understand. Update Rudiment and try again.`,
    );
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

  records.forEach((record, index) => validateSessionRecord(record, index));
  return { schemaVersion, records: [...mergeFactsById(records, compareSessionRecords).values()] };
}
