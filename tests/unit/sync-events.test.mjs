import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  createEvent,
  historyRecordToEvent,
  historyRecordsToEvents,
  mergeEventLogs,
  missingEvents,
  parseEventLogExport,
  projectMastery,
  projectProfiles,
  projectSessions,
  projectSettings,
  serializeEventLog,
  SYNC_EVENT_TYPES,
} from '../../web/js/sync-events.mjs';

const device = 'device-a';
const profile = 'profile-1';
const at = '2026-12-17T10:00:00Z';

const event = (type, data, overrides = {}) =>
  createEvent({ type, occurredAt: at, deviceId: device, profileId: profile, data, ...overrides });

const rename = (name, overrides = {}) =>
  event(SYNC_EVENT_TYPES.PROFILE_RENAMED, { name }, overrides);

const sessionRecord = (overrides = {}) => ({
  id: 'session-1',
  endedAt: at,
  exerciseId: 'single-stroke',
  summary: { score: 91, matched: 9, expected: 10, results: [{ note: 38 }] },
  observed: [{ note: 38, milliseconds: 4 }],
  ...overrides,
});

test('events are sealed with a stable content-derived id', () => {
  const first = rename('Alice');
  const second = rename('Alice');
  assert.equal(first.id, second.id);
  assert.notEqual(first.id, rename('Alicia').id);
  assert.ok(Object.isFrozen(first));
  assert.ok(Object.isFrozen(first.data));
  assert.throws(() => {
    first.data = { name: 'Mallory' };
  }, /read-only|Cannot assign/);
  assert.throws(() => {
    first.data.name = 'Mallory';
  }, /read-only|Cannot assign/);
});

test('validation rejects malformed, unknown, unsupported and tampered events', () => {
  assert.throws(
    () => event('profile.exploded', { name: 'Alice' }),
    /unknown type/,
  );
  assert.throws(
    () => event(SYNC_EVENT_TYPES.PROFILE_CREATED, { name: '' }),
    /profile name/,
  );
  assert.throws(
    () => event(SYNC_EVENT_TYPES.MASTERY_CHANGED, { exerciseId: 'x', mastery: 'high' }),
    /mastery must be a finite number/,
  );
  assert.throws(
    () => event(SYNC_EVENT_TYPES.SETTINGS_CHANGED, { key: 'theme' }),
    /setting value is missing/,
  );
  assert.throws(
    () =>
      createEvent({
        type: SYNC_EVENT_TYPES.PROFILE_RENAMED,
        occurredAt: 'never',
        deviceId: device,
        profileId: profile,
        data: { name: 'Alice' },
      }),
    /occurrence time/,
  );
  assert.throws(
    () =>
      createEvent({
        type: SYNC_EVENT_TYPES.PROFILE_RENAMED,
        occurredAt: at,
        deviceId: '',
        profileId: profile,
        data: { name: 'Alice' },
      }),
    /device id/,
  );
  assert.throws(
    () =>
      createEvent({
        type: SYNC_EVENT_TYPES.PROFILE_RENAMED,
        occurredAt: at,
        deviceId: device,
        profileId: profile,
        data: { name: 'Alice' },
        schemaVersion: 99,
      }),
    /sync format 99/,
  );

  const tampered = { ...rename('Alice'), id: 'profile.renamed:forged' };
  assert.throws(() => mergeEventLogs([tampered]), /id does not match its content/);
});

test('session events publish the summary only, never per-hit detail', () => {
  const summaryEvent = historyRecordToEvent(sessionRecord(), { deviceId: device, profileId: profile });
  assert.equal(summaryEvent.data.sessionId, 'session-1');
  assert.deepEqual(summaryEvent.data.summary, { score: 91, matched: 9, expected: 10 });
  assert.equal(summaryEvent.data.observed, undefined);
  assert.equal(summaryEvent.data.summary.results, undefined);

  assert.throws(
    () =>
      event(SYNC_EVENT_TYPES.SESSION_COMPLETED, {
        sessionId: 'session-1',
        endedAt: at,
        summary: { score: 91, results: [{ note: 38 }] },
      }),
    /per-hit detail/,
  );
  assert.throws(
    () =>
      event(SYNC_EVENT_TYPES.SESSION_COMPLETED, {
        sessionId: 'session-1',
        endedAt: at,
        summary: { score: 91 },
        observed: [{ note: 38 }],
      }),
    /per-hit detail/,
  );
});

test('merging is order independent, idempotent and reports duplicates', () => {
  const events = [
    rename('Alice'),
    event(SYNC_EVENT_TYPES.MASTERY_CHANGED, { exerciseId: 'x', mastery: 0.5 }),
    event(SYNC_EVENT_TYPES.SETTINGS_CHANGED, { key: 'theme', value: 'dark' }),
    event(SYNC_EVENT_TYPES.PROFILE_CREATED, { name: 'Alice' }),
  ];
  const forward = mergeEventLogs(events.slice(0, 2), events.slice(2));
  const reverse = mergeEventLogs(events.slice(2).reverse(), events.slice(0, 2).reverse());
  assert.deepEqual(forward.events, reverse.events);
  assert.equal(forward.unique, 4);
  assert.equal(forward.duplicates, 0);

  const repeated = mergeEventLogs(events, events, events);
  assert.deepEqual(repeated.events, forward.events);
  assert.equal(repeated.received, 12);
  assert.equal(repeated.unique, 4);
  assert.equal(repeated.duplicates, 8);
});

test('conflicting profile edits resolve identically in every merge order', () => {
  const fromA = rename('Alice', { deviceId: 'device-a' });
  const fromB = rename('Alicia', { deviceId: 'device-b' });

  const forward = projectProfiles(mergeEventLogs([fromA], [fromB]).events);
  const reverse = projectProfiles(mergeEventLogs([fromB], [fromA]).events);
  assert.equal(forward.get(profile).name, 'Alicia');
  assert.deepEqual([...forward], [...reverse]);

  // A later event from any device beats the tie-break.
  const later = rename('Alicia II', { deviceId: 'device-a', occurredAt: '2026-12-17T11:00:00Z' });
  assert.equal(projectProfiles(mergeEventLogs([later], [fromA, fromB]).events).get(profile).name, 'Alicia II');
});

test('profile projection applies creation then renames', () => {
  const created = event(SYNC_EVENT_TYPES.PROFILE_CREATED, { name: 'Alice' }, { occurredAt: '2026-12-17T09:00:00Z' });
  const renamed = rename('Alice Cooper', { occurredAt: '2026-12-17T10:00:00Z' });
  const projected = projectProfiles(mergeEventLogs([renamed], [created]).events).get(profile);
  assert.equal(projected.name, 'Alice Cooper');
  assert.equal(projected.createdAt, '2026-12-17T09:00:00Z');
  assert.equal(projected.updatedAt, '2026-12-17T10:00:00Z');
});

test('mastery, settings and sessions keep the latest event per key', () => {
  const oldMastery = event(SYNC_EVENT_TYPES.MASTERY_CHANGED, { exerciseId: 'x', mastery: 0.2 }, { occurredAt: '2026-12-17T09:00:00Z' });
  const newMastery = event(SYNC_EVENT_TYPES.MASTERY_CHANGED, { exerciseId: 'x', mastery: 0.8 }, { occurredAt: '2026-12-17T11:00:00Z' });
  assert.equal([...projectMastery(mergeEventLogs([newMastery], [oldMastery]).events).values()][0].mastery, 0.8);

  const oldTheme = event(SYNC_EVENT_TYPES.SETTINGS_CHANGED, { key: 'theme', value: 'light' }, { occurredAt: '2026-12-17T09:00:00Z' });
  const newTheme = event(SYNC_EVENT_TYPES.SETTINGS_CHANGED, { key: 'theme', value: 'dark' }, { occurredAt: '2026-12-17T11:00:00Z' });
  assert.equal([...projectSettings(mergeEventLogs([oldTheme], [newTheme]).events).values()][0].value, 'dark');

  const oldSession = historyRecordToEvent(sessionRecord({ summary: { score: 50 } }), { deviceId: device, profileId: profile });
  const newSession = historyRecordToEvent(
    sessionRecord({ endedAt: '2026-12-17T12:00:00Z', summary: { score: 95 } }),
    { deviceId: device, profileId: profile },
  );
  const sessions = projectSessions(mergeEventLogs([newSession], [oldSession]).events);
  assert.equal([...sessions.values()][0].summary.score, 95);
});

test('history batches and missing-event diffing are canonical', () => {
  const records = [sessionRecord(), sessionRecord({ id: 'session-2' })];
  const events = historyRecordsToEvents(records, { deviceId: device, profileId: profile });
  assert.equal(events.length, 2);
  const merged = mergeEventLogs(events).events;
  assert.deepEqual(missingEvents([], merged), merged);
  assert.deepEqual(missingEvents(merged, merged), []);
  assert.deepEqual(missingEvents([], [...merged].reverse()).map(item => item.id), merged.map(item => item.id));
});

test('event log export round-trips and rejects unsupported or malformed logs', () => {
  const log = [rename('Alice'), event(SYNC_EVENT_TYPES.PROFILE_CREATED, { name: 'Bob' }, { profileId: 'profile-2' })];
  const parsed = parseEventLogExport(serializeEventLog(log));
  assert.equal(parsed.schemaVersion, 1);
  assert.deepEqual(parsed.events, mergeEventLogs(log).events);

  assert.deepEqual(parseEventLogExport(JSON.stringify(log)).events, mergeEventLogs(log).events);
  assert.throws(() => parseEventLogExport('{not json'), /not valid JSON/);
  assert.throws(() => parseEventLogExport('{"hello":1}'), /does not contain a Rudiment sync log/);
  assert.throws(
    () => parseEventLogExport(JSON.stringify({ schemaVersion: 2, events: [] })),
    /schema version 2/,
  );
  assert.throws(
    () => parseEventLogExport(JSON.stringify({ schemaVersion: 0, events: [] })),
    /invalid schema version/,
  );
});
