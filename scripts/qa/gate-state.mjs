import { execFileSync, spawnSync } from 'node:child_process';
import { link, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
import path from 'node:path';

function gitEnvironment(extra = {}) {
  return {
    ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_'))),
    ...extra,
  };
}

export function absoluteGitDir(root = process.cwd()) {
  return execFileSync('git', ['rev-parse', '--absolute-git-dir'], {
    cwd: root,
    encoding: 'utf8',
    env: gitEnvironment(),
  }).trim();
}

export function qaLockPath(root = process.cwd()) {
  return path.join(absoluteGitDir(root), 'rudiment-qa.lock');
}

export async function acquireQaLock(root = process.cwd()) {
  const lockPath = qaLockPath(root);
  const record = {
    pid: process.pid,
    command: process.argv.slice(1).join(' '),
    startedAt: new Date().toISOString(),
  };
  await mkdir(path.dirname(lockPath), { recursive: true });
  const tempPath = `${lockPath}.${process.pid}.${randomUUID()}.tmp`;
  try {
    await writeFile(tempPath, `${JSON.stringify(record, null, 2)}\n`, { flag: 'wx' });
    await link(tempPath, lockPath);
    await rm(tempPath, { force: true });
    return { lockPath, record, acquired: true };
  } catch (error) {
    await rm(tempPath, { force: true });
    if (error.code !== 'EEXIST') throw error;
    let active;
    try {
      active = JSON.parse(await readFile(lockPath, 'utf8'));
    } catch {
      active = null;
    }
    if (active?.pid) {
      try {
        process.kill(active.pid, 0);
        return {
          lockPath,
          record: active,
          acquired: false,
          activeDescription: `${active.command ?? 'unknown QA run'} (PID ${active.pid})`,
        };
      } catch (error) {
        if (error.code !== 'ESRCH') throw error;
      }
    }
    await rm(lockPath, { force: true });
    return acquireQaLock(root);
  }
}

export async function releaseQaLock(lockPath) {
  await rm(lockPath, { force: true });
}

export function headTree(root = process.cwd()) {
  return execFileSync('git', ['rev-parse', 'HEAD^{tree}'], {
    cwd: root,
    encoding: 'utf8',
    env: gitEnvironment(),
  }).trim();
}

export function worktreeIsClean(root = process.cwd()) {
  const unstaged = spawnSync('git', ['diff', '--quiet', '--'], {
    cwd: root,
    stdio: ['ignore', 'ignore', 'ignore'],
    env: gitEnvironment(),
  });
  const staged = spawnSync('git', ['diff', '--cached', '--quiet', '--'], {
    cwd: root,
    stdio: ['ignore', 'ignore', 'ignore'],
    env: gitEnvironment(),
  });
  const untracked = spawnSync('git', ['ls-files', '--others', '--exclude-standard', '--exclude=quality-results/**'], {
    cwd: root,
    encoding: 'utf8',
    env: gitEnvironment(),
  });
  return unstaged.status === 0 && staged.status === 0 && untracked.status === 0 && untracked.stdout.trim().length === 0;
}

export function gateCacheKey(profile, selected) {
  return `${profile}:${[...selected].join(',')}`;
}

export async function readGateCache(root = process.cwd()) {
  const resultDirectory = path.join(root, 'quality-results');
  try {
    return JSON.parse(await readFile(path.join(resultDirectory, 'qa-cache.json'), 'utf8'));
  } catch (error) {
    if (error.code === 'ENOENT') return {};
    throw error;
  }
}

export async function recordGateCache(profile, tree, root = process.cwd()) {
  const resultDirectory = path.join(root, 'quality-results');
  await mkdir(resultDirectory, { recursive: true });
  const cache = await readGateCache(root);
  cache[profile] = { tree, recordedAt: new Date().toISOString() };
  await writeFile(path.join(resultDirectory, 'qa-cache.json'), `${JSON.stringify(cache, null, 2)}\n`);
}
