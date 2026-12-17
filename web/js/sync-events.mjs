// Append-only sync event log (issue 463, sequencing step 2).
//
// Sync must never be a mutable blob: every change is an immutable event whose
// id is derived from its content. Merging two devices' logs is therefore a set
// union, which is commutative, associative and idempotent. Projections (profile
// name, mastery, settings, session summaries) replay the merged log in one
// total order, so conflicting edits resolve identically on every device and in
// any arrival order.
//
// Session events carry the summary only; per-hit detail stays in the local
// history store and is never published. Payload encryption, passkey identity
// and relay transport are separate concerns that consume this model.
//
// This module is free of IndexedDB, DOM, crypto and network access so the merge
// rules can be unit tested in Node.

import { mergeFactsById, stableStringify } from './history-import.mjs';

/** Newest event format this build understands. */
export const SYNC_EVENT_SCHEMA_VERSION = 1;
/** A corrupt or hostile log must not exhaust memory before validation. */
export const MAX_SYNC_EVENTS = 200000;

export const SYNC_EVENT_TYPES = Object.freeze({
  SESSION_COMPLETED: 'session.completed',
  MASTERY_CHANGED: 'mastery.changed',
  PROFILE_CREATED: 'profile.created',
  PROFILE_RENAMED: 'profile.renamed',
  SETTINGS_CHANGED: 'settings.changed',
});

const EVENT_TYPE_VALUES = new Set(Object.values(SYNC_EVENT_TYPES));

const compareText = (left, right) => (left < right ? -1 : left > right ? 1 : 0);
const isPlainObject = value =>
  Boolean(value) && typeof value === 'object' && !Array.isArray(value);

// Events are append-only, so their payload must not be mutable through a shared
// reference either; a later in-place edit would make the derived id a lie.
function deepFreeze(value) {
  if (value && typeof value === 'object' && !Object.isFrozen(value)) {
    Object.freeze(value);
    for (const child of Object.values(value)) deepFreeze(child);
  }
  return value;
}

function requireText(value, label) {
  if (typeof value !== 'string' || !value.trim()) throw new Error(`${label} is missing.`);
}

function optionalNumber(value, label) {
  if (value === undefined) return;
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    throw new Error(`${label} must be a finite number.`);
  }
}

/**
 * The immutable content that identifies an event. Two relays (or two imports)
 * delivering the same event produce the same id, so the union collapses them.
 */
function eventIdentity(event) {
  return {
    schemaVersion: event.schemaVersion,
    type: event.type,
    occurredAt: event.occurredAt,
    deviceId: event.deviceId,
    profileId: event.profileId,
    data: event.data,
  };
}

/** Content-derived event id; never depends on arrival order or wall clock now. */
export function deriveEventId(event) {
  return `${event.type}:${stableStringify(eventIdentity(event))}`;
}

/**
 * Seal one event. The returned object is frozen: the log is append-only, so an
 * event that was already merged can never be mutated in place.
 */
export function createEvent({
  type,
  occurredAt,
  deviceId,
  profileId,
  data,
  schemaVersion = SYNC_EVENT_SCHEMA_VERSION,
}) {
  const event = { schemaVersion, type, occurredAt, deviceId, profileId, data };
  event.id = deriveEventId(event);
  validateEvent(event);
  return deepFreeze(event);
}

/** Validate one event, including its derived id and type-specific payload. */
export function validateEvent(event, index = 0) {
  const label = `Event ${index + 1}`;
  if (!isPlainObject(event)) throw new Error(`${label} is not a sync event.`);

  const version = event.schemaVersion ?? 0;
  if (!Number.isInteger(version) || version < 1) {
    throw new Error(`${label} has an invalid schema version.`);
  }
  if (version > SYNC_EVENT_SCHEMA_VERSION) {
    throw new Error(
      `${label} uses sync format ${version}, which this version of Rudiment does not understand. Update Rudiment and try again.`,
    );
  }
  if (!EVENT_TYPE_VALUES.has(event.type)) {
    throw new Error(`${label} has an unknown type (${String(event.type)}).`);
  }
  if (typeof event.occurredAt !== 'string' || Number.isNaN(Date.parse(event.occurredAt))) {
    throw new Error(`${label} has no valid occurrence time.`);
  }
  requireText(event.deviceId, `${label} device id`);
  requireText(event.profileId, `${label} profile id`);
  if (!isPlainObject(event.data)) throw new Error(`${label} has no payload.`);
  if (typeof event.id !== 'string' || event.id !== deriveEventId(event)) {
    throw new Error(`${label} id does not match its content.`);
  }

  switch (event.type) {
    case SYNC_EVENT_TYPES.PROFILE_CREATED:
    case SYNC_EVENT_TYPES.PROFILE_RENAMED:
      requireText(event.data.name, `${label} profile name`);
      break;
    case SYNC_EVENT_TYPES.MASTERY_CHANGED:
      requireText(event.data.exerciseId, `${label} exercise id`);
      if (typeof event.data.mastery !== 'number' || !Number.isFinite(event.data.mastery)) {
        throw new Error(`${label} mastery must be a finite number.`);
      }
      break;
    case SYNC_EVENT_TYPES.SETTINGS_CHANGED:
      requireText(event.data.key, `${label} setting key`);
      if (!Object.hasOwn(event.data, 'value')) throw new Error(`${label} setting value is missing.`);
      break;
    case SYNC_EVENT_TYPES.SESSION_COMPLETED: {
      requireText(event.data.sessionId, `${label} session id`);
      if (typeof event.data.endedAt !== 'string' || Number.isNaN(Date.parse(event.data.endedAt))) {
        throw new Error(`${label} has no valid session completion time.`);
      }
      if (!isPlainObject(event.data.summary)) throw new Error(`${label} has no session summary.`);
      // Only the summary may leave the device: publishing per-hit detail would
      // leak far more than the issue allows and bloat every relay event.
      if (
        Object.hasOwn(event.data, 'observed') ||
        Object.hasOwn(event.data, 'results') ||
        Object.hasOwn(event.data.summary, 'results') ||
        Object.hasOwn(event.data.summary, 'observed')
      ) {
        throw new Error(`${label} carries per-hit detail; only session summaries are published.`);
      }
      optionalNumber(event.data.summary.score, `${label} score`);
      optionalNumber(event.data.summary.matched, `${label} matched count`);
      optionalNumber(event.data.summary.expected, `${label} expected count`);
      break;
    }
    default:
      break;
  }
  return event;
}

/**
 * Total order used for replay and conflict resolution. Occurrence time first,
 * then the device that observed it, then the content id. It never depends on
 * which log arrived first, so every device projects the same state.
 */
export function compareEvents(left, right) {
  const time = compareText(String(left.occurredAt), String(right.occurredAt));
  if (time !== 0) return time;
  const device = compareText(String(left.deviceId), String(right.deviceId));
  if (device !== 0) return device;
  return compareText(String(left.id), String(right.id));
}

/**
 * Union any number of event logs. Duplicates collapse by id and the result is
 * sorted canonically. Returns counts so a caller can report what was new.
 */
export function mergeEventLogs(...logs) {
  const all = logs.flat();
  if (all.length > MAX_SYNC_EVENTS) {
    throw new Error(`This sync log has too many events (${all.length}).`);
  }
  all.forEach((event, index) => validateEvent(event, index));
  const byId = mergeFactsById(all, compareEvents);
  const events = [...byId.values()].sort(compareEvents);
  return { events, received: all.length, unique: events.length, duplicates: all.length - events.length };
}

/** Events present in `remote` but not yet in `local`, in canonical order. */
export function missingEvents(local, remote) {
  const known = new Set(local.map(event => event.id));
  return [...remote].filter(event => !known.has(event.id)).sort(compareEvents);
}

const inOrder = events => [...events].sort(compareEvents);

/**
 * Replay profile lifecycle events into one state per profile id. Conflicting
 * renames (same time, different devices) resolve by compareEvents, so the
 * result is independent of merge order.
 */
export function projectProfiles(events) {
  const profiles = new Map();
  for (const event of inOrder(events)) {
    const id = event.profileId;
    const profile = profiles.get(id) || { id, name: null, createdAt: null, updatedAt: null };
    if (event.type === SYNC_EVENT_TYPES.PROFILE_CREATED) {
      profile.name = event.data.name;
      profile.createdAt ??= event.occurredAt;
    } else if (event.type === SYNC_EVENT_TYPES.PROFILE_RENAMED) {
      profile.name = event.data.name;
    }
    profile.updatedAt = event.occurredAt;
    profiles.set(id, profile);
  }
  return profiles;
}

/** Replay mastery changes; the last event in canonical order wins per exercise. */
export function projectMastery(events) {
  const mastery = new Map();
  for (const event of inOrder(events)) {
    if (event.type !== SYNC_EVENT_TYPES.MASTERY_CHANGED) continue;
    mastery.set(`${event.profileId}\u0000${event.data.exerciseId}`, {
      profileId: event.profileId,
      exerciseId: event.data.exerciseId,
      mastery: event.data.mastery,
      occurredAt: event.occurredAt,
      eventId: event.id,
    });
  }
  return mastery;
}

/** Replay settings changes; the last event in canonical order wins per key. */
export function projectSettings(events) {
  const settings = new Map();
  for (const event of inOrder(events)) {
    if (event.type !== SYNC_EVENT_TYPES.SETTINGS_CHANGED) continue;
    settings.set(`${event.profileId}\u0000${event.data.key}`, {
      profileId: event.profileId,
      key: event.data.key,
      value: event.data.value,
      occurredAt: event.occurredAt,
      eventId: event.id,
    });
  }
  return settings;
}

/** Replay completed-session summaries; conflicting copies resolve canonically. */
export function projectSessions(events) {
  const sessions = new Map();
  for (const event of inOrder(events)) {
    if (event.type !== SYNC_EVENT_TYPES.SESSION_COMPLETED) continue;
    sessions.set(`${event.profileId}\u0000${event.data.sessionId}`, {
      profileId: event.profileId,
      sessionId: event.data.sessionId,
      exerciseId: event.data.exerciseId,
      endedAt: event.data.endedAt,
      summary: event.data.summary,
      occurredAt: event.occurredAt,
      eventId: event.id,
    });
  }
  return sessions;
}

/**
 * Convert one local history record into a summary-only sync event. The record's
 * per-hit detail (`observed`, `summary.results`) is deliberately dropped; the
 * local history store remains its owner.
 */
export function historyRecordToEvent(record, { deviceId, profileId }) {
  return createEvent({
    type: SYNC_EVENT_TYPES.SESSION_COMPLETED,
    occurredAt: record.endedAt,
    deviceId,
    profileId,
    data: {
      sessionId: record.id,
      exerciseId: record.exerciseId,
      endedAt: record.endedAt,
      summary: {
        score: record.summary?.score,
        matched: record.summary?.matched,
        expected: record.summary?.expected,
      },
    },
  });
}

/** Convert a batch of history records into summary-only sync events. */
export function historyRecordsToEvents(records, options) {
  return records.map(record => historyRecordToEvent(record, options));
}

/**
 * Parse an exported event log. Accepts a bare event array or a versioned
 * `{schemaVersion, events}` envelope, validates everything before use and
 * returns the canonical deduplicated log.
 */
export function parseEventLogExport(text) {
  let payload;
  try {
    payload = JSON.parse(text);
  } catch {
    throw new Error('This file is not valid JSON.');
  }

  let schemaVersion = SYNC_EVENT_SCHEMA_VERSION;
  let events;
  if (Array.isArray(payload)) {
    events = payload;
  } else if (isPlainObject(payload) && Array.isArray(payload.events)) {
    schemaVersion = payload.schemaVersion ?? SYNC_EVENT_SCHEMA_VERSION;
    if (!Number.isInteger(schemaVersion) || schemaVersion < 1) {
      throw new Error('This sync log has an invalid schema version.');
    }
    if (schemaVersion > SYNC_EVENT_SCHEMA_VERSION) {
      throw new Error(
        `This sync log uses schema version ${schemaVersion}, which this version of Rudiment does not understand. Update Rudiment and try again.`,
      );
    }
    events = payload.events;
  } else {
    throw new Error('This file does not contain a Rudiment sync log.');
  }

  return { schemaVersion, ...mergeEventLogs(events) };
}

/** Serialise the canonical log (summary-only by construction). */
export function serializeEventLog(events) {
  const merged = mergeEventLogs(events).events;
  return JSON.stringify({ schemaVersion: SYNC_EVENT_SCHEMA_VERSION, events: merged });
}
