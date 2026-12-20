import assert from 'node:assert/strict';
import test from 'node:test';
import { evaluateAggregate } from './browser-accessibility-aggregate.mjs';

const passing = {
  buildResult: 'success',
  browserResult: 'success',
  accessibilityResult: 'success',
  browserSkip: '',
  accessibilitySkip: '',
  browserEvidence: 'executed',
  accessibilityEvidence: 'executed',
};

test('both suites with executed evidence pass', () => {
  assert.deepEqual(evaluateAggregate(passing), { ok: true, skipped: false, errors: [] });
});

test('a failed, cancelled or skipped child is never a pass', () => {
  for (const result of ['failure', 'cancelled', 'skipped', '']) {
    for (const key of ['buildResult', 'browserResult', 'accessibilityResult']) {
      const outcome = evaluateAggregate({ ...passing, [key]: result });
      assert.equal(outcome.ok, false, `${key}=${result}`);
      assert.equal(outcome.errors.length, 1);
    }
  }
});

test('the documented scope skip passes only when both suites skip together', () => {
  const both = evaluateAggregate({
    ...passing,
    browserSkip: 'true',
    accessibilitySkip: 'true',
    browserEvidence: '',
    accessibilityEvidence: '',
  });
  assert.equal(both.ok, true);
  assert.equal(both.skipped, true);

  for (const [browserSkip, accessibilitySkip] of [
    ['true', ''],
    ['', 'true'],
  ]) {
    const inconsistent = evaluateAggregate({ ...passing, browserSkip, accessibilitySkip });
    assert.equal(inconsistent.ok, false, `${browserSkip}/${accessibilitySkip}`);
  }
});

test('a failed build is rejected even when both suites claim the scope skip', () => {
  const outcome = evaluateAggregate({
    ...passing,
    buildResult: 'failure',
    browserSkip: 'true',
    accessibilitySkip: 'true',
    browserEvidence: '',
    accessibilityEvidence: '',
  });
  assert.equal(outcome.ok, false);
  assert.equal(outcome.errors.length, 1);
});

test('a successful job without executed evidence is rejected', () => {
  for (const key of ['browserEvidence', 'accessibilityEvidence']) {
    const outcome = evaluateAggregate({ ...passing, [key]: '' });
    assert.equal(outcome.ok, false, key);
    assert.equal(outcome.errors.length, 1);
  }
});
