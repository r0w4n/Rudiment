import { execFileSync, spawnSync } from 'node:child_process';
import { mkdir, open, readFile, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';

export function absoluteGitDir(root = process.cwd()) {
  return execFileSync('git', ['rev-parse', '--absolute-git-dir'], {
    cwd: root,
    encoding: 'utf8',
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
  try {
    const handle = await open(lockPath, 'wx');
    await handle.writeFile(`${JSON.stringify(record, null, 2)}\n`);
    await handle.close();
    return { lockPath, record, acquired: true };
  } catch (error) {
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
  }).trim();
}

export function worktreeIsClean(root = process.cwd()) {
  const unstaged = spawnSync('git', ['diff', '--quiet', '--'], {
    cwd: root,
    stdio: ['ignore', 'ignore', 'ignore'],
  });
  const staged = spawnSync('git', ['diff', '--cached', '--quiet', '--'], {
    cwd: root,
    stdio: ['ignore', 'ignore', 'ignore'],
  });
  return unstaged.status === 0 && staged.status === 0;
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
