import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  compareSessionRecords,
  mergeFactsById,
  mergeSessionRecord,
  parseHistoryExport,
  stableStringify,
} from '../../web/js/history-import.mjs';

const record = (id, overrides = {}) => ({
  id,
  endedAt: '2026-11-10T18:00:00Z',
  exerciseId: 'exercise',
  exerciseTitle: 'Exercise',
  bpm: 80,
  inputMode: 'demo',
  scoringVersion: 'v3',
  toleranceMs: 60,
  latencyMs: 0,
  summary: { score: 80, matched: 8, expected: 10, results: [] },
  observed: [],
  schemaVersion: 1,
  mode: 'performance',
  ...overrides,
});

test('parses the current bare-array export', () => {
  const parsed = parseHistoryExport(JSON.stringify([record('a'), record('b')]));
  assert.equal(parsed.schemaVersion, 1);
  assert.deepEqual(
    parsed.records.map((item) => item.id),
    ['a', 'b'],
  );
});

test('parses a versioned envelope and rejects unsupported versions', () => {
  const parsed = parseHistoryExport(
    JSON.stringify({ schemaVersion: 1, records: [record('a')] }),
  );
  assert.equal(parsed.records.length, 1);
  assert.throws(
    () => parseHistoryExport(JSON.stringify({ schemaVersion: 2, records: [] })),
    /schema version 2/,
  );
  assert.throws(
    () => parseHistoryExport(JSON.stringify({ schemaVersion: 0, records: [] })),
    /invalid schema version/,
  );
});

test('rejects malformed files and records before anything is written', () => {
  assert.throws(() => parseHistoryExport('{not json'), /not valid JSON/);
  assert.throws(() => parseHistoryExport('{"hello":1}'), /does not contain Rudiment history/);
  assert.throws(() => parseHistoryExport(JSON.stringify([{ id: 'a' }])), /completion time/);
  assert.throws(
    () => parseHistoryExport(JSON.stringify([record('a', { endedAt: 'never' })])),
    /completion time/,
  );
  assert.throws(
    () => parseHistoryExport(JSON.stringify([record('a', { summary: null })])),
    /session summary/,
  );
  assert.throws(
    () => parseHistoryExport(JSON.stringify([record('a', { schemaVersion: 99 })])),
    /session format 99/,
  );
});

test('duplicate ids collapse deterministically regardless of file order', () => {
  const older = record('same', { endedAt: '2026-11-10T18:00:00Z' });
  const newer = record('same', { endedAt: '2026-11-10T19:00:00Z' });
  const forward = parseHistoryExport(JSON.stringify([older, newer])).records;
  const reverse = parseHistoryExport(JSON.stringify([newer, older])).records;
  assert.deepEqual(forward, reverse);
  assert.equal(forward.length, 1);
  assert.equal(forward[0].endedAt, '2026-11-10T19:00:00Z');
});

test('conflict order prefers completion time, then completeness, then content', () => {
  const base = record('a');
  const later = record('a', { endedAt: '2026-11-10T18:01:00Z' });
  assert.ok(compareSessionRecords(later, base) > 0);

  const sparse = record('a', { observed: [] });
  const detailed = record('a', {
    observed: [{ note: 38, milliseconds: 1 }],
    summary: { score: 80, results: [{ note: 38 }] },
  });
  assert.ok(compareSessionRecords(detailed, sparse) > 0);

  // Same id, same time, same amount of detail, different score: the canonical
  // content tie-break still yields one total order.
  const low = record('a', { summary: { score: 40, results: [] } });
  const high = record('a', { summary: { score: 90, results: [] } });
  const first = compareSessionRecords(low, high);
  assert.equal(first, -compareSessionRecords(high, low));
  assert.notEqual(first, 0);
});

test('merge is idempotent and commutative', () => {
  const left = record('a', { endedAt: '2026-11-10T18:00:00Z' });
  const right = record('a', { endedAt: '2026-11-10T19:00:00Z' });

  assert.equal(mergeSessionRecord(null, left).action, 'added');
  assert.equal(mergeSessionRecord(left, left).action, 'unchanged');
  assert.equal(mergeSessionRecord(left, right).action, 'updated');
  assert.equal(mergeSessionRecord(right, left).action, 'unchanged');

  const forward = mergeSessionRecord(left, right).record;
  const reverse = mergeSessionRecord(right, left).record;
  assert.deepEqual(forward, reverse);
});

test('stable stringify ignores object key order but preserves arrays', () => {
  assert.equal(stableStringify({ b: 1, a: [2, 3] }), stableStringify({ a: [2, 3], b: 1 }));
  assert.notEqual(stableStringify({ a: [2, 3] }), stableStringify({ a: [3, 2] }));
});

test('the immutable-fact union is shared with the sync event log', () => {
  // sync-events.mjs merges events with this exact primitive, so import and the
  // future relay log cannot drift into two different conflict rules.
  const facts = [
    { id: 'a', rank: 1 },
    { id: 'b', rank: 5 },
    { id: 'a', rank: 3 },
  ];
  const merged = mergeFactsById(facts, (left, right) => left.rank - right.rank);
  assert.equal(merged.size, 2);
  assert.equal(merged.get('a').rank, 3);
  assert.equal(merged.get('b').rank, 5);
  const reversed = mergeFactsById([...facts].reverse(), (left, right) => left.rank - right.rank);
  assert.equal(reversed.get('a').rank, 3);
  assert.equal(reversed.get('b').rank, 5);
});
