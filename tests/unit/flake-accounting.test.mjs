import assert from 'node:assert/strict';
import test from 'node:test';
import {
  collectRunAttempts,
  formatSummary,
  formatUnavailable,
  recoveredJobs,
} from '../../scripts/qa/flake-accounting.mjs';

test('reports jobs that fail and pass on later attempts', () => {
  const attempts = [
    {
      attempt: 1,
      jobs: [
        { name: 'Browser correctness (Chrome shard 1/3)', conclusion: 'failure' },
        { name: 'Code quality, unit tests, and build', conclusion: 'success' },
      ],
    },
    {
      attempt: 2,
      jobs: [
        { name: 'Browser correctness (Chrome shard 1/3)', conclusion: 'success' },
        { name: 'Code quality, unit tests, and build', conclusion: 'success' },
      ],
    },
  ];
  assert.deepEqual(recoveredJobs(attempts), [
    { name: 'Browser correctness (Chrome shard 1/3)', failedAttempt: 1, passedAttempt: 2 },
  ]);
  assert.match(formatSummary(attempts), /Chrome shard 1\/3.*\| 1 \| 2 \|/);
});

test('does not count a failure without a later success or a success before failure', () => {
  const attempts = [
    { attempt: 1, jobs: [{ name: 'job', conclusion: 'success' }] },
    { attempt: 2, jobs: [{ name: 'job', conclusion: 'failure' }] },
    { attempt: 3, jobs: [{ name: 'other', conclusion: 'failure' }] },
  ];
  assert.deepEqual(recoveredJobs(attempts), []);
  assert.match(formatSummary(attempts), /No jobs failed and then passed/);
});

test('fetches each run attempt from the GitHub Actions API', async () => {
  const requests = [];
  const attempts = await collectRunAttempts({
    apiUrl: 'https://api.github.test',
    repository: 'owner/repo',
    runId: '42',
    runAttempt: 2,
    token: 'token',
    fetchImpl: async (url, options) => {
      requests.push({ url: String(url), options });
      return {
        ok: true,
        json: async () => ({ jobs: [{ name: `job-${requests.length}`, conclusion: 'success' }] }),
      };
    },
  });
  assert.deepEqual(
    requests.map(({ url }) => url),
    [
      'https://api.github.test/repos/owner/repo/actions/runs/42/attempts/1/jobs?per_page=100',
      'https://api.github.test/repos/owner/repo/actions/runs/42/attempts/2/jobs?per_page=100',
    ],
  );
  assert.equal(requests[0].options.headers.authorization, 'Bearer token');
  assert.equal(attempts.length, 2);
});

test('rejects invalid attempt numbers and renders unavailable accounting without blocking', async () => {
  await assert.rejects(
    collectRunAttempts({
      apiUrl: 'https://api.github.test',
      repository: 'owner/repo',
      runId: '42',
      runAttempt: Number.NaN,
      token: 'token',
      fetchImpl: async () => assert.fail('invalid attempts must not call the API'),
    }),
    /Invalid GitHub Actions run attempt/,
  );
  assert.match(formatUnavailable(new Error('API unavailable')), /Accounting unavailable: API unavailable/);
});
