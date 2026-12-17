import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  compareEvents,
  eventLogFromHistory,
  materializeEventLog,
  mergeEventLog,
  parseSyncEventLog,
} from '../../web/js/sync-event-log.mjs';

const event = (id, overrides = {}) => ({
  id,
  type: 'profile.renamed',
  subject: 'player-1',
  deviceId: 'device-a',
  lamport: 1,
  recordedAt: '2026-12-17T10:00:00Z',
  schemaVersion: 1,
  payload: { name: 'Ada' },
  ...overrides,
});

const record = (id, overrides = {}) => ({
  id,
  endedAt: '2026-12-17T10:00:00Z',
  exerciseId: 'exercise',
  summary: { score: 80, results: [] },
  observed: [],
  schemaVersion: 1,
  ...overrides,
});

test('duplicate events collapse to one by id', () => {
  const merged = mergeEventLog([event('e1'), event('e1')]);
  assert.equal(merged.length, 1);
  assert.equal(merged[0].id, 'e1');
});

test('merge is idempotent and independent of input order', () => {
  const first = event('e1', { lamport: 1 });
  const second = event('e2', { lamport: 2, recordedAt: '2026-12-17T11:00:00Z' });
  const forward = mergeEventLog([first, second]);
  const reverse = mergeEventLog([second, first]);
  assert.deepEqual(forward, reverse);
  assert.deepEqual(mergeEventLog(forward), forward);
});

test('conflicting profile edits resolve by logical clock regardless of arrival order', () => {
  const older = event('rename-old', { lamport: 2, payload: { name: 'Old' } });
  const newer = event('rename-new', { lamport: 5, recordedAt: '2026-12-17T09:00:00Z', payload: { name: 'New' } });

  for (const order of [
    [older, newer],
    [newer, older],
  ]) {
    const state = materializeEventLog(mergeEventLog(order));
    assert.deepEqual(state.profiles, [{ id: 'player-1', name: 'New', deleted: false }]);
  }
});

test('equal clocks break the tie deterministically by device then event id', () => {
  const fromA = event('e-a', { deviceId: 'device-a', payload: { name: 'A' } });
  const fromB = event('e-b', { deviceId: 'device-b', payload: { name: 'B' } });
  assert.ok(compareEvents(fromB, fromA) > 0);
  assert.deepEqual(materializeEventLog(mergeEventLog([fromB, fromA])).profiles[0].name, 'B');
  assert.deepEqual(materializeEventLog(mergeEventLog([fromA, fromB])).profiles[0].name, 'B');
});

test('a deletion tombstone wins over an older rename and a later recreation wins again', () => {
  const created = event('created', { type: 'profile.created', lamport: 1, payload: { name: 'Ada' } });
  const renamed = event('renamed', { lamport: 2, payload: { name: 'Ada L.' } });
  const deleted = event('deleted', { type: 'profile.deleted', lamport: 3, payload: {} });
  assert.equal(materializeEventLog(mergeEventLog([created, renamed, deleted])).profiles[0].deleted, true);

  const recreated = event('recreated', { type: 'profile.created', lamport: 4, payload: { name: 'Ada again' } });
  const state = materializeEventLog(mergeEventLog([deleted, recreated, created, renamed]));
  assert.deepEqual(state.profiles, [{ id: 'player-1', name: 'Ada again', deleted: false }]);
});

test('out-of-order and duplicate performance events keep the same session winner as history import', () => {
  const older = record('s1', { endedAt: '2026-12-17T10:00:00Z' });
  const newer = record('s1', { endedAt: '2026-12-17T10:05:00Z' });
  const events = eventLogFromHistory([older, newer, older]);

  const forward = materializeEventLog(mergeEventLog(events)).sessions;
  const reverse = materializeEventLog(mergeEventLog([...events].reverse())).sessions;
  assert.equal(forward.length, 1);
  assert.equal(forward[0].endedAt, '2026-12-17T10:05:00Z');
  assert.deepEqual(forward, reverse);
});

test('settings and mastery keep the latest value per key', () => {
  const oldSetting = event('s-old', { type: 'settings.changed', subject: 'bpm', lamport: 1, payload: { value: 60 } });
  const newSetting = event('s-new', { type: 'settings.changed', subject: 'bpm', lamport: 4, payload: { value: 90 } });
  const mastery = event('m-1', { type: 'mastery.changed', subject: 'exercise-1', lamport: 2, payload: { value: 'mastered' } });

  const state = materializeEventLog(mergeEventLog([oldSetting, mastery, newSetting]));
  assert.deepEqual(state.settings, { bpm: 90 });
  assert.deepEqual(state.mastery, { 'exercise-1': 'mastered' });
});

test('parsing rejects unsupported versions and malformed events before use', () => {
  const valid = { schemaVersion: 1, events: [event('e1')] };
  assert.equal(parseSyncEventLog(JSON.stringify(valid)).events.length, 1);

  assert.throws(() => parseSyncEventLog('{not json'), /not valid JSON/);
  assert.throws(() => parseSyncEventLog(JSON.stringify({ hello: 1 })), /does not contain a Rudiment sync log/);
  assert.throws(() => parseSyncEventLog(JSON.stringify({ schemaVersion: 2, events: [] })), /schema version 2/);
  assert.throws(() => parseSyncEventLog(JSON.stringify({ schemaVersion: 0, events: [] })), /invalid schema version/);
  assert.throws(
    () => parseSyncEventLog(JSON.stringify({ schemaVersion: 1, events: [event('e1', { lamport: -1 })] })),
    /logical clock/,
  );
  assert.throws(
    () => parseSyncEventLog(JSON.stringify({ schemaVersion: 1, events: [event('e1', { recordedAt: 'never' })] })),
    /recorded time/,
  );
  assert.throws(
    () => parseSyncEventLog(JSON.stringify({ schemaVersion: 1, events: [event('e1', { schemaVersion: 99 })] })),
    /event format 99/,
  );
});
