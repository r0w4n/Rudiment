import { test } from 'node:test';
import assert from 'node:assert/strict';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { execFileSync, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const hookPath = fileURLToPath(new URL('../../.githooks/pre-push', import.meta.url));

const cleanEnv = (extra = {}) => ({
  ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_'))),
  ...extra,
});

function fixture(qaExit = 0) {
  const root = mkdtempSync(path.join(tmpdir(), 'rudiment-pre-push-'));
  const repo = path.join(root, 'repo');
  mkdirSync(repo);
  execFileSync('git', ['init', '-q', repo], { env: cleanEnv() });
  const bin = path.join(root, 'bin');
  mkdirSync(bin);
  const log = path.join(root, 'qa.log');
  const npm = path.join(bin, 'npm');
  writeFileSync(npm, ['#!/bin/sh', `printf 'args=%s\\n' "$*" >> '${log}'`, `exit ${qaExit}`, ''].join('\n'));
  chmodSync(npm, 0o755);
  return { root, repo, bin, log };
}

function run(fixtureDir, input = '') {
  const result = spawnSync('sh', [hookPath], {
    cwd: fixtureDir.repo,
    input,
    encoding: 'utf8',
    env: cleanEnv({ PATH: `${fixtureDir.bin}:${process.env.PATH}` }),
  });
  const calls = existsSync(fixtureDir.log)
    ? readFileSync(fixtureDir.log, 'utf8').trim().split('\n').filter(Boolean)
    : [];
  return { ...result, calls };
}

test('pre-push runs the fail-fast gate for update and deletion inputs', () => {
  for (const input of [
    '',
    '(delete) 0000000000000000000000000000000000000000 refs/heads/main aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n',
  ]) {
    const fixtureDir = fixture();
    const result = run(fixtureDir, input);
    assert.equal(result.status, 0);
    assert.deepEqual(result.calls, ['args=run qa:pre-push -- --fail-fast']);
  }
});

test('a QA failure propagates from pre-push', () => {
  const fixtureDir = fixture(7);
  const result = run(fixtureDir);
  assert.equal(result.status, 7);
  assert.deepEqual(result.calls, ['args=run qa:pre-push -- --fail-fast']);
});
