import assert from 'node:assert/strict';
import test from 'node:test';
import { estimateDetailBytes, joinSessionRecord, splitSessionRecord } from '../../web/js/session-history.mjs';

function record() {
  return {
    id: 'run-1',
    bpm: 120,
    summary: {
      score: 98,
      matched: 2,
      results: [{ expected_id: 'a' }, { expected_id: 'b' }],
    },
    observed: [{ timestamp_ms: 10 }, { timestamp_ms: 20 }],
    aggregates: { perfect: 2 },
    schemaVersion: 2,
  };
}

test('splitting keeps the compact index small and the detail intact', () => {
  const { session, detail } = splitSessionRecord(record());
  assert.deepEqual(session.observed, []);
  assert.deepEqual(session.summary.results, []);
  assert.equal(session.summary.score, 98);
  assert.deepEqual(session.aggregates, { perfect: 2 });
  assert.equal(session.id, 'run-1');
  assert.deepEqual(detail, {
    id: 'run-1',
    observed: [{ timestamp_ms: 10 }, { timestamp_ms: 20 }],
    results: [{ expected_id: 'a' }, { expected_id: 'b' }],
  });
});

test('joining restores the original record', () => {
  const original = record();
  const { session, detail } = splitSessionRecord(original);
  assert.deepEqual(joinSessionRecord(session, detail), original);
});

test('legacy sessions with inline detail and no side record still load', () => {
  const legacy = record();
  assert.deepEqual(joinSessionRecord(legacy, undefined), legacy);
});

test('the detail-size proxy counts inline hits and results only', () => {
  const legacy = record();
  assert.equal(estimateDetailBytes(legacy), 2 * 525 + 2 * 377);
  const { session } = splitSessionRecord(legacy);
  assert.equal(estimateDetailBytes(session), 0);
});

test('a detail record wins over stale inline fields', () => {
  const session = { id: 'run-1', summary: { score: 50, results: [{ stale: true }] }, observed: [{ stale: true }] };
  const joined = joinSessionRecord(session, { id: 'run-1', observed: [{ fresh: true }], results: [{ fresh: true }] });
  assert.deepEqual(joined.observed, [{ fresh: true }]);
  assert.deepEqual(joined.summary.results, [{ fresh: true }]);
  assert.equal(joined.summary.score, 50);
});
