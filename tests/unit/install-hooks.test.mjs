import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  accessSync,
  constants,
  existsSync,
  mkdirSync,
  mkdtempSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { execFileSync, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const installerPath = fileURLToPath(new URL('../../scripts/install-hooks.sh', import.meta.url));

// Git exports repository-local GIT_* variables while running hooks. The
// fixture must not inherit them, or its git commands would operate on the
// outer repository instead of the temporary one.
const cleanEnv = (extra = {}) => ({
  ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_'))),
  ...extra,
});

function git(cwd, args) {
  return execFileSync('git', args, { cwd, encoding: 'utf8', env: cleanEnv() }).trim();
}

function createRepo(root, name) {
  const repo = path.join(root, name);
  mkdirSync(repo);
  git(repo, ['init', '-q']);
  git(repo, ['config', 'user.email', 'test@example.com']);
  git(repo, ['config', 'user.name', 'Test User']);
  const hooks = path.join(repo, '.githooks');
  mkdirSync(hooks);
  writeFileSync(path.join(hooks, 'pre-commit'), '#!/bin/sh\nexit 0\n');
  writeFileSync(path.join(hooks, 'pre-push'), '#!/bin/sh\nexit 0\n');
  writeFileSync(path.join(repo, '.gitignore'), 'node_modules/\n');
  git(repo, ['add', '.githooks', '.gitignore']);
  git(repo, ['commit', '-q', '-m', 'fixture']);
  return realpathSync(repo);
}

function installFrom(cwd) {
  return spawnSync('sh', [installerPath], {
    cwd,
    encoding: 'utf8',
    env: cleanEnv(),
  });
}

function assertExecutable(file) {
  accessSync(file, constants.X_OK);
}

test('installing from a linked worktree pins hooks to the main checkout', (t) => {
  const root = mkdtempSync(path.join(tmpdir(), 'rudiment-install-hooks-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const main = createRepo(root, 'main');
  const linked = path.join(root, 'linked');
  git(main, ['worktree', 'add', '-q', '-b', 'linked-branch', linked]);
  const linkedPath = realpathSync(linked);

  const result = installFrom(linkedPath);
  assert.equal(result.status, 0, result.stderr);

  const expected = path.join(main, '.githooks');
  assert.equal(git(main, ['config', '--get', 'core.hooksPath']), expected);
  assert.equal(git(linkedPath, ['config', '--get', 'core.hooksPath']), expected);
  assert.equal(git(main, ['rev-parse', '--git-path', 'hooks']), expected);
  assert.equal(git(linkedPath, ['rev-parse', '--git-path', 'hooks']), expected);
  assert.match(result.stdout, new RegExp(`Configured core\\.hooksPath: ${expected.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`));
  assert.match(result.stdout, /Resolved hooks path/);
  assertExecutable(path.join(expected, 'pre-commit'));
  assertExecutable(path.join(expected, 'pre-push'));

  git(main, ['worktree', 'remove', '--force', linkedPath]);
  assert.ok(!existsSync(linkedPath), 'linked worktree is deleted');
  assert.ok(existsSync(expected), 'hooks directory survives in the main checkout');
  assertExecutable(path.join(expected, 'pre-push'));
  assert.equal(git(main, ['rev-parse', '--git-path', 'hooks']), expected);
});

test('installing from the main checkout keeps the main .githooks path', (t) => {
  const root = mkdtempSync(path.join(tmpdir(), 'rudiment-install-hooks-main-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const main = createRepo(root, 'main');

  const result = installFrom(main);
  assert.equal(result.status, 0, result.stderr);
  assert.equal(git(main, ['config', '--get', 'core.hooksPath']), path.join(main, '.githooks'));
  assertExecutable(path.join(main, '.githooks', 'pre-commit'));
  assertExecutable(path.join(main, '.githooks', 'pre-push'));
});
