import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  compareSessionRecords,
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
  summary: {
    score: 80,
    matched: 8,
    expected: 10,
    missed: 2,
    extras: 0,
    wrong_instrument: 0,
    mean_abs_error_ms: 20,
    signed_mean_error_ms: 0,
    timing_consistency_ms: 10,
    scoring_version: 'v3',
    results: [],
  },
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
  const parsed = parseHistoryExport(JSON.stringify({ schemaVersion: 1, records: [record('a')] }));
  assert.equal(parsed.records.length, 1);
  assert.throws(() => parseHistoryExport(JSON.stringify({ schemaVersion: 2, records: [] })), /schema version 2/);
  assert.throws(() => parseHistoryExport(JSON.stringify({ schemaVersion: 0, records: [] })), /invalid schema version/);
});

test('rejects malformed files and records before anything is written', () => {
  assert.throws(() => parseHistoryExport('{not json'), /not valid JSON/);
  assert.throws(() => parseHistoryExport('{"hello":1}'), /does not contain Rudiment history/);
  assert.throws(() => parseHistoryExport(JSON.stringify([{ id: 'a' }])), /completion time/);
  assert.throws(() => parseHistoryExport(JSON.stringify([record('a', { endedAt: 'never' })])), /completion time/);
  assert.throws(() => parseHistoryExport(JSON.stringify([record('a', { summary: null })])), /session summary/);
  // An empty summary used to pass validation, get written, and then be dropped
  // by the Rust reload because SessionSummary's required fields were missing.
  assert.throws(() => parseHistoryExport(JSON.stringify([record('a', { summary: {} })])), /session summary/);
  assert.throws(() => parseHistoryExport(JSON.stringify([record('a', { inputMode: 'theremin' })])), /input mode/);
  assert.throws(() => parseHistoryExport(JSON.stringify([record('a', { exerciseId: undefined })])), /exercise id/);
  assert.throws(() => parseHistoryExport(JSON.stringify([record('a', { schemaVersion: 99 })])), /session format 99/);
  assert.throws(
    () => parseHistoryExport(JSON.stringify([record('a', { schemaVersion: 0, mode: 'practice' })])),
    /legacy session/,
  );
  assert.throws(
    () => parseHistoryExport(JSON.stringify([record('a', { schemaVersion: undefined, mode: 'practice' })])),
    /legacy session/,
  );
  assert.equal(
    parseHistoryExport(JSON.stringify([record('a', { schemaVersion: 0, mode: undefined })])).records.length,
    1,
  );
});

test('rejects records the Rust reload would drop', () => {
  const base = record('a');
  // `stars` is a u8 and the summary counts are usize (u32 on wasm32).
  assert.throws(
    () =>
      parseHistoryExport(
        JSON.stringify([
          record('a', {
            aggregates: { perfect: 0, good: 0, early: 0, late: 0, mastery: false, stars: 300 },
          }),
        ]),
      ),
    /session aggregates/,
  );
  assert.throws(
    () => parseHistoryExport(JSON.stringify([record('a', { summary: { ...base.summary, matched: 0x1_0000_0000 } })])),
    /session summary/,
  );
  // HitResult requires window_ms, instrument and judgement.
  assert.throws(
    () => parseHistoryExport(JSON.stringify([record('a', { summary: { ...base.summary, results: [{}] } })])),
    /summary result/,
  );
  // ObservedHit requires timestamp_ms, instrument, velocity and source.
  assert.throws(() => parseHistoryExport(JSON.stringify([record('a', { observed: [{}] })])), /observed hit/);
  assert.throws(
    () =>
      parseHistoryExport(
        JSON.stringify([
          record('a', {
            observed: [{ timestamp_ms: 1000, instrument: 'snare', velocity: 256, source: 'demo' }],
          }),
        ]),
      ),
    /observed hit/,
  );
});

test('accepts the stored HitResult and ObservedHit shape', () => {
  const base = record('a');
  const parsed = parseHistoryExport(
    JSON.stringify([
      record('a', {
        summary: {
          ...base.summary,
          results: [{ window_ms: 100, instrument: 'snare', judgement: 'perfect' }],
        },
        observed: [{ timestamp_ms: 1000, instrument: 'snare', velocity: 100, source: 'demo' }],
        aggregates: { perfect: 1, good: 0, early: 0, late: 0, mastery: false, stars: 255 },
      }),
    ]),
  );
  assert.equal(parsed.records.length, 1);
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

test('conflict order compares instants, not timestamp text (issue 775)', () => {
  // "...00Z" sorts after "...00.900Z" as text because 'Z' > '.', yet it is
  // 900 ms older. The older, less detailed copy must not replace the newer one.
  const existing = record('same-session', {
    endedAt: '2026-12-28T12:00:00.900Z',
    observed: [{ timestamp_ms: 1000, instrument: 'snare', velocity: 100, source: 'demo' }],
  });
  const older = record('same-session', { endedAt: '2026-12-28T12:00:00Z', observed: [] });
  assert.ok(compareSessionRecords(existing, older) > 0);
  assert.deepEqual(mergeSessionRecord(existing, older), { record: existing, action: 'unchanged' });

  // Equal instants written with different precision or an explicit offset are
  // a tie, so completeness decides rather than string order.
  const offset = record('same-session', {
    endedAt: '2026-12-28T13:00:00+01:00',
    observed: [],
  });
  const detailed = record('same-session', {
    endedAt: '2026-12-28T12:00:00.000Z',
    observed: [{ timestamp_ms: 1000, instrument: 'snare', velocity: 100, source: 'demo' }],
  });
  assert.ok(compareSessionRecords(detailed, offset) > 0);
  assert.ok(compareSessionRecords(offset, detailed) < 0);
  assert.equal(mergeSessionRecord(detailed, offset).action, 'unchanged');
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
