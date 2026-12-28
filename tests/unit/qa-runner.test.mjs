import { test } from 'node:test';
import assert from 'node:assert/strict';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { execFileSync, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { acquireQaLock, headTree, recordGateCache, releaseQaLock } from '../../scripts/qa/gate-state.mjs';

const runner = fileURLToPath(new URL('../../scripts/qa/run.mjs', import.meta.url));

const cleanEnv = (extra = {}) => ({
  ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_'))),
  ...extra,
});

function git(root, args) {
  execFileSync('git', args, { cwd: root, stdio: 'ignore', env: cleanEnv() });
}

function fixture(exitStatus = 0) {
  const root = mkdtempSync(path.join(tmpdir(), 'rudiment-qa-runner-'));
  git(root, ['init', '-q']);
  git(root, ['config', 'user.email', 'qa@example.com']);
  git(root, ['config', 'user.name', 'QA']);
  writeFileSync(path.join(root, 'README.md'), 'fixture\n');
  git(root, ['add', 'README.md']);
  git(root, ['commit', '-qm', 'fixture']);
  const tools = mkdtempSync(path.join(tmpdir(), 'rudiment-qa-tools-'));
  const bin = path.join(tools, 'bin');
  mkdirSync(bin);
  const log = path.join(tools, 'npm.log');
  const npm = path.join(bin, 'npm');
  writeFileSync(npm, `#!/bin/sh\nprintf 'run\\n' >> '${log}'\nexit ${exitStatus}\n`);
  chmodSync(npm, 0o755);
  return { root, bin, log };
}

function run(root, bin, args) {
  return spawnSync(process.execPath, [runner, ...args], {
    cwd: root,
    encoding: 'utf8',
    env: cleanEnv({ PATH: `${bin}:${process.env.PATH}`, FORCE_COLOR: '0' }),
  });
}

test('fail-fast stops after the first failed check and writes reports', () => {
  const { root, bin, log } = fixture(1);
  const result = run(root, bin, ['--checks=eslint,format', '--fail-fast']);
  assert.equal(result.status, 1);
  assert.equal(readFileSync(log, 'utf8').trim().split('\n').length, 1);
  assert.match(result.stdout, /FAIL JavaScript\/TypeScript lint/);
  assert.doesNotMatch(result.stdout, /RUN  Repository formatting/);
  const report = JSON.parse(readFileSync(path.join(root, 'quality-results/latest.json'), 'utf8'));
  assert.equal(report.gate, 'failed');
  assert.equal(report.results.length, 1);
  rmSync(root, { recursive: true, force: true });
});

test('tree cache hits for a clean unchanged HEAD and misses for a dirty worktree', async () => {
  const { root, bin } = fixture(0);
  const tree = headTree(root);
  await recordGateCache('pre-push:eslint', tree, root);
  const cached = run(root, bin, ['pre-push', '--checks=eslint', '--fail-fast']);
  assert.equal(cached.status, 0);
  assert.match(cached.stdout, /QA PASS: cached for unchanged HEAD\^\{tree\}/);

  writeFileSync(path.join(root, 'README.md'), 'changed\n');
  const dirty = run(root, bin, ['pre-push', '--checks=eslint', '--fail-fast']);
  assert.equal(dirty.status, 0);
  assert.doesNotMatch(dirty.stdout, /cached for unchanged HEAD/);
  rmSync(root, { recursive: true, force: true });
});

test('gate success records the HEAD tree and profile', () => {
  const { root, bin } = fixture(0);
  const result = run(root, bin, ['pre-push', '--checks=eslint', '--fail-fast']);
  assert.equal(result.status, 0);
  const cache = JSON.parse(readFileSync(path.join(root, 'quality-results/qa-cache.json'), 'utf8'));
  assert.equal(cache['pre-push:eslint'].tree, headTree(root));
  rmSync(root, { recursive: true, force: true });
});

test('untracked source files prevent a stale gate cache hit', async () => {
  const { root, bin } = fixture(0);
  await recordGateCache('pre-push:eslint', headTree(root), root);
  writeFileSync(path.join(root, 'untracked.js'), 'export const extra = true;\n');
  const result = run(root, bin, ['pre-push', '--checks=eslint', '--fail-fast']);
  assert.equal(result.status, 0);
  assert.match(result.stdout, /PASS JavaScript\/TypeScript lint/);
  assert.doesNotMatch(result.stdout, /QA PASS: cached/);
  rmSync(root, { recursive: true, force: true });
});

test('per-worktree lock rejects a second active QA run', async () => {
  const root = mkdtempSync(path.join(tmpdir(), 'rudiment-qa-lock-'));
  git(root, ['init', '-q']);
  const first = await acquireQaLock(root);
  assert.equal(first.acquired, true);
  const second = await acquireQaLock(root);
  assert.equal(second.acquired, false);
  assert.match(second.activeDescription, /PID \d+/);
  await releaseQaLock(first.lockPath);
});
