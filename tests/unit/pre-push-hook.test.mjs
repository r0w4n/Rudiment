import { test } from 'node:test';
import assert from 'node:assert/strict';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { execFileSync, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

// R09: the actual pre-push hook decides from the complete Git input whether a
// push is a nonempty set of unambiguous branch deletions. The QA command is a
// recording stub here, so the assertions cover routing and exit propagation
// without running the real suite.
const hookPath = fileURLToPath(new URL('../../.githooks/pre-push', import.meta.url));

// Git exports repository-local GIT_* variables while running hooks. The
// fixture must not inherit them, or its git commands (and the hook under test)
// would operate on the outer repository instead of the temporary one.
const cleanEnv = (extra = {}) => ({
  ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_'))),
  ...extra,
});

const zero = (length = 40) => '0'.repeat(length);
const oid = (seed) => seed.repeat(40).slice(0, 40);
const deletion = (branch, remote = oid('a')) => `(delete) ${zero()} refs/heads/${branch} ${remote}`;
const update = (branch = 'main') => `refs/heads/${branch} ${oid('b')} refs/heads/${branch} ${oid('c')}`;
const creation = () => `HEAD ${oid('b')} refs/heads/fresh ${zero()}`;
const tag = () => `refs/tags/v1 ${oid('b')} refs/tags/v1 ${zero()}`;

function fixture(qaExit = 0) {
  const root = mkdtempSync(path.join(tmpdir(), 'rudiment-pre-push-'));
  const repo = path.join(root, 'repo');
  mkdirSync(repo);
  execFileSync('git', ['init', '-q', repo], { env: cleanEnv() });
  const bin = path.join(root, 'bin');
  mkdirSync(bin);
  const log = path.join(root, 'qa.log');
  const npm = path.join(bin, 'npm');
  writeFileSync(
    npm,
    [
      '#!/bin/sh',
      `printf 'args=%s\\n' "$*" >> '${log}'`,
      `printf 'perf=%s\\n' "\${RUDIMENT_PRE_PUSH_PERF:-0}" >> '${log}'`,
      `exit ${qaExit}`,
      '',
    ].join('\n'),
  );
  chmodSync(npm, 0o755);
  return { root, repo, bin, log };
}

function run(fixtureDir, records, { env = {} } = {}) {
  const input = Array.isArray(records)
    ? records.map((record) => `${record}\n`).join('')
    : records;
  const result = spawnSync('sh', [hookPath], {
    cwd: fixtureDir.repo,
    input,
    encoding: 'utf8',
    env: cleanEnv({ PATH: `${fixtureDir.bin}:${process.env.PATH}`, ...env }),
  });
  const calls = existsSync(fixtureDir.log)
    ? readFileSync(fixtureDir.log, 'utf8').trim().split('\n').filter(Boolean)
    : [];
  return { ...result, calls };
}

function assertRunsQa(records, label, options) {
  const fixtureDir = fixture();
  const result = run(fixtureDir, records, options);
  assert.equal(result.status, 0, `${label}: hook exit`);
  assert.deepEqual(result.calls, ['args=run qa:pre-push', 'perf=0'], `${label}: QA runs exactly once`);
}

function assertSkipsQa(records, label) {
  const fixtureDir = fixture();
  const result = run(fixtureDir, records);
  assert.equal(result.status, 0, `${label}: hook exit`);
  assert.deepEqual(result.calls, [], `${label}: QA is skipped`);
}

test('deletion-only pushes skip QA', () => {
  assertSkipsQa([deletion('main')], 'single deletion');
  assertSkipsQa([deletion('main'), deletion('feature', oid('d'))], 'multiple deletions');
});

test('every other push shape runs QA exactly once', () => {
  assertRunsQa([update()], 'update');
  assertRunsQa([creation()], 'creation has a zero REMOTE id');
  assertRunsQa([tag()], 'tag creation');
  assertRunsQa([`(delete) ${zero()} refs/tags/v1 ${oid('a')}`], 'tag deletion is not a branch deletion');
  assertRunsQa([deletion('main'), update()], 'mixed delete then update');
  assertRunsQa([update(), deletion('main')], 'mixed update then delete');
  assertRunsQa([], 'empty input');
  assertRunsQa('', 'no input at all');
  assertRunsQa([`refs/heads/main ${oid('b')} refs/heads/main`], 'three fields');
  assertRunsQa([`${update()} extra`], 'five fields');
  assertRunsQa([update(), '', deletion('main')], 'empty record among valid ones');
  assertRunsQa([`(delete) ${oid('b')} refs/heads/main ${oid('c')}`], 'delete marker with a nonzero local id');
  assertRunsQa([`refs/heads/main ${zero()} refs/heads/main ${oid('c')}`], 'zero local id without the delete marker');
  assertRunsQa([`(delete) ${zero()} refs/heads/main ${zero()}`], 'deletion with a zero remote id');
  assertRunsQa([`(delete) ${zero()} refs/heads/ ${oid('a')}`], 'remote branch ref without a name');
  assertRunsQa([`(delete) ${zero(39)} refs/heads/main ${oid('a')}`], 'zero id of the wrong length');
  assertRunsQa([`(delete) ${zero(64)} refs/heads/main ${oid('a')}`], 'sha256-length zero id in a sha1 repository');
});

test('a QA failure still propagates from a normal push', () => {
  const fixtureDir = fixture(7);
  const result = run(fixtureDir, [update()]);
  assert.equal(result.status, 7);
  assert.deepEqual(result.calls, ['args=run qa:pre-push', 'perf=0']);
});

test('the performance option reaches the normal QA path', () => {
  const fixtureDir = fixture();
  const result = run(fixtureDir, [update()], { env: { RUDIMENT_PRE_PUSH_PERF: '1' } });
  assert.equal(result.status, 0);
  assert.deepEqual(result.calls, ['args=run qa:pre-push', 'perf=1']);
  assert.match(result.stdout, /Fast performance checks were enabled/);
});
