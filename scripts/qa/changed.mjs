import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

function gitEnvironment(extra = {}) {
  return {
    ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_'))),
    ...extra,
  };
}

export function stagedFiles(root = process.cwd()) {
  const staged = spawnSync('git', ['diff', '--cached', '--name-only', '--diff-filter=ACMRD', '-z'], {
    cwd: root,
    encoding: 'utf8',
    env: gitEnvironment(),
  });
  if (staged.status !== 0) {
    throw new Error(staged.stderr.trim() || `git diff exited with status ${staged.status ?? 'unknown'}.`);
  }
  return staged.stdout.split('\0').filter(Boolean);
}

export function selectStagedChecks(files, root = process.cwd()) {
  const existing = files.filter((file) => existsSync(path.join(root, file)));
  return {
    files,
    existing,
    rustFmt: files.some((file) => /\.rs$/i.test(file)),
    prettier: existing.filter((file) => /\.(?:js|mjs|ts|tsx|jsx|css|html|json|md|ya?ml)$/i.test(file)),
    eslint: existing.filter((file) => /\.(?:js|mjs|ts|tsx|jsx)$/i.test(file)),
  };
}

function runSelection(root = process.cwd()) {
  const files = stagedFiles(root);
  if (!files.length) {
    console.log('No staged files require QA checks.');
    return 0;
  }

  const selected = selectStagedChecks(files, root);
  if (!selected.rustFmt && !selected.prettier.length && !selected.eslint.length) {
    console.log(`No configured fast checks apply to ${files.length} staged file(s).`);
    return 0;
  }

  if (selected.rustFmt) {
    const rust = spawnSync('cargo', ['fmt', '--all', '--', '--check'], {
      cwd: root,
      stdio: 'inherit',
      env: process.env,
    });
    if (rust.status !== 0) return rust.status ?? 1;
  }

  if (selected.prettier.length) {
    const prettier = spawnSync('npx', ['prettier', '--check', ...selected.prettier], {
      cwd: root,
      stdio: 'inherit',
      env: process.env,
    });
    if (prettier.status !== 0) return prettier.status ?? 1;
  }

  if (selected.eslint.length) {
    const eslint = spawnSync('npx', ['eslint', ...selected.eslint], {
      cwd: root,
      stdio: 'inherit',
      env: process.env,
    });
    if (eslint.status !== 0) return eslint.status ?? 1;
  }

  return 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    process.exitCode = runSelection();
  } catch (error) {
    process.stderr.write(`${error.message}\n`);
    process.exitCode = 1;
  }
}
