// Append-only sync event log (issue 463, sequencing step 2).
//
// Sync is designed around immutable facts, never a mutable blob: every change
// is an event with a stable id, and the local state is a deterministic
// materialisation of the events seen so far. Events merge as a set union, so
// duplicates collapse, order does not matter, and two devices that saw the
// same events converge on the same state.
//
// Conflicting edits (two renames of one profile, for example) are ordered by a
// Lamport clock first, then wall-clock time, device id and event id. That is a
// total order independent of arrival order, so every device picks the same
// winner. Completed performances keep their existing record comparison
// (history-import.mjs) so import and sync agree on the surviving session.
//
// This module is free of IndexedDB, DOM and network access so the merge rules
// can be unit tested in Node; bridge.js owns storage and transport.

import { compareSessionRecords, stableStringify } from './history-import.mjs';

/** Envelope schema this build understands. */
export const SYNC_EVENT_SCHEMA_VERSION = 1;
/** Newest per-event record format this build understands. */
export const SYNC_EVENT_RECORD_VERSION = 1;
/** A corrupt or hostile file must not exhaust memory before validation. */
export const MAX_SYNC_EVENTS = 100000;

/** Event types that carry materialisable state today. */
export const SYNC_EVENT_TYPES = Object.freeze([
  'profile.created',
  'profile.renamed',
  'profile.deleted',
  'session.completed',
  'settings.changed',
  'mastery.changed',
]);

const compareText = (left, right) => (left < right ? -1 : left > right ? 1 : 0);

/** True when a parsed JSON value looks like a sync event-log envelope. */
export function isSyncEventLog(value) {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value) && Array.isArray(value.events);
}

/**
 * Total order over events. Later Lamport clocks win; ties fall back to
 * completion time, device id and finally the event id, so the winner never
 * depends on which event arrived first.
 */
export function compareEvents(left, right) {
  const lamport = (left?.lamport ?? 0) - (right?.lamport ?? 0);
  if (lamport !== 0) return lamport;
  const time = compareText(String(left?.recordedAt ?? ''), String(right?.recordedAt ?? ''));
  if (time !== 0) return time;
  const device = compareText(String(left?.deviceId ?? ''), String(right?.deviceId ?? ''));
  if (device !== 0) return device;
  return compareText(String(left?.id ?? ''), String(right?.id ?? ''));
}

// Two events claiming the same id are a conflict, not two facts. Performances
// use the record order shared with history import; everything else uses the
// logical clock order.
function compareSameId(left, right) {
  if (left?.type === 'session.completed' && right?.type === 'session.completed') {
    return compareSessionRecords(left.payload?.record, right.payload?.record);
  }
  const ordered = compareEvents(left, right);
  return ordered !== 0 ? ordered : compareText(stableStringify(left), stableStringify(right));
}

/**
 * Union of any number of event logs. Duplicate ids collapse to the
 * deterministic winner, and the result is sorted so callers can compare logs
 * directly. mergeEventLog(a, b) === mergeEventLog(b, a).
 */
export function mergeEventLog(...logs) {
  const byId = new Map();
  for (const log of logs) {
    for (const event of log ?? []) {
      const existing = byId.get(event.id);
      if (!existing) byId.set(event.id, event);
      else if (compareSameId(existing, event) < 0) byId.set(event.id, event);
    }
  }
  return [...byId.values()].sort(compareEvents);
}

/** Derive one immutable event per stored performance. */
export function eventLogFromHistory(records) {
  return (records ?? []).map((record) => ({
    id: `session:${record.id}`,
    type: 'session.completed',
    subject: record.id,
    deviceId: 'local',
    lamport: 0,
    recordedAt: record.endedAt,
    schemaVersion: SYNC_EVENT_RECORD_VERSION,
    payload: { record },
  }));
}

/**
 * The relay-facing form of an event. Session events keep the summary and the
 * exercise identity but drop per-hit detail: sync carries practice outcomes,
 * not every strike, and a relay payload should stay small.
 */
export function summarizeEvent(event) {
  if (event?.type !== 'session.completed') return event;
  const record = event.payload?.record;
  if (!record) return event;
  const recordWithoutHits = { ...record };
  delete recordWithoutHits.observed;
  const summary = { ...(record.summary ?? {}) };
  delete summary.results;
  return {
    ...event,
    payload: {
      ...event.payload,
      record: { ...recordWithoutHits, summary },
    },
  };
}

/**
 * Fold an event log into the state every device should agree on. Profile
 * events keep the latest edit per profile (including a deletion tombstone),
 * performances keep the same winner as history import, and settings/mastery
 * keep the latest value per key.
 */
export function materializeEventLog(events) {
  const profiles = new Map();
  const sessions = new Map();
  const settings = new Map();
  const mastery = new Map();
  const sessionProfiles = {};

  for (const event of events ?? []) {
    if (event.type === 'session.completed') {
      const record = event.payload?.record;
      const existing = sessions.get(event.subject);
      if (!existing || compareSessionRecords(existing, record) < 0) sessions.set(event.subject, record);
      if (event.payload?.profileId) sessionProfiles[event.subject] = event.payload.profileId;
    } else if (event.type.startsWith('profile.')) {
      const existing = profiles.get(event.subject);
      if (!existing || compareEvents(existing, event) < 0) profiles.set(event.subject, event);
    } else if (event.type === 'settings.changed') {
      const existing = settings.get(event.subject);
      if (!existing || compareEvents(existing, event) < 0) settings.set(event.subject, event);
    } else if (event.type === 'mastery.changed') {
      const existing = mastery.get(event.subject);
      if (!existing || compareEvents(existing, event) < 0) mastery.set(event.subject, event);
    }
  }

  const latestValues = (map) =>
    Object.fromEntries([...map.entries()].sort(([left], [right]) => compareText(left, right)).map(([key, event]) => [key, event.payload?.value]));

  return {
    profiles: [...profiles.values()]
      .map((event) => ({ id: event.subject, name: event.payload?.name ?? '', deleted: event.type === 'profile.deleted' }))
      .sort((left, right) => compareText(left.id, right.id)),
    sessions: [...sessions.values()],
    sessionProfiles,
    settings: latestValues(settings),
    mastery: latestValues(mastery),
  };
}

function validateEvent(event, index) {
  const label = `Event ${index + 1}`;
  if (!event || typeof event !== 'object' || Array.isArray(event)) throw new Error(`${label} is not a sync event.`);
  if (typeof event.id !== 'string' || !event.id.trim()) throw new Error(`${label} has no id.`);
  if (typeof event.type !== 'string' || !event.type.trim()) throw new Error(`${label} has no type.`);
  if (typeof event.subject !== 'string' || !event.subject.trim()) throw new Error(`${label} has no subject.`);
  if (typeof event.deviceId !== 'string' || !event.deviceId.trim()) throw new Error(`${label} has no device id.`);
  if (!Number.isInteger(event.lamport) || event.lamport < 0) throw new Error(`${label} has an invalid logical clock.`);
  if (typeof event.recordedAt !== 'string' || Number.isNaN(Date.parse(event.recordedAt))) {
    throw new Error(`${label} has no valid recorded time.`);
  }
  if (!event.payload || typeof event.payload !== 'object' || Array.isArray(event.payload)) {
    throw new Error(`${label} has no payload.`);
  }
  const version = event.schemaVersion ?? 0;
  if (!Number.isInteger(version) || version < 1) throw new Error(`${label} has an invalid event schema version.`);
  if (version > SYNC_EVENT_RECORD_VERSION) {
    throw new Error(`${label} uses event format ${version}, which this version of Rudiment does not understand. Update Rudiment and try again.`);
  }
}

/**
 * Parse and validate a sync event-log envelope before anything is written.
 * Accepts the JSON text or an already parsed value.
 */
export function parseSyncEventLog(input) {
  let payload = input;
  if (typeof input === 'string') {
    try {
      payload = JSON.parse(input);
    } catch {
      throw new Error('This file is not valid JSON.');
    }
  }
  if (!isSyncEventLog(payload)) throw new Error('This file does not contain a Rudiment sync log.');

  const schemaVersion = payload.schemaVersion ?? SYNC_EVENT_SCHEMA_VERSION;
  if (!Number.isInteger(schemaVersion) || schemaVersion < 1) {
    throw new Error('This sync log has an invalid schema version.');
  }
  if (schemaVersion > SYNC_EVENT_SCHEMA_VERSION) {
    throw new Error(`This sync log uses schema version ${schemaVersion}, which this version of Rudiment does not understand. Update Rudiment and try again.`);
  }
  if (payload.events.length > MAX_SYNC_EVENTS) {
    throw new Error(`This sync log has too many events (${payload.events.length}).`);
  }
  payload.events.forEach(validateEvent);
  return { schemaVersion, events: mergeEventLog(payload.events) };
}
