import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(new URL('../../scripts/qa/build-provenance.mjs', import.meta.url));
const gitEnv = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_')));

async function writeTree(root, files) {
  for (const [file, content] of Object.entries(files)) {
    await mkdir(path.dirname(path.join(root, file)), { recursive: true });
    await writeFile(path.join(root, file), content);
  }
}

async function gitInit(root) {
  const run = (args) => execFileSync('git', args, { cwd: root, stdio: 'pipe', env: gitEnv });
  run(['init', '-q']);
  run(['config', 'user.name', 'Test']);
  run(['config', 'user.email', 'test@example.com']);
  return run;
}

const distFiles = {
  'dist/index.html': '<html></html>',
  'dist/public/bridge.js': 'bridge',
  'dist/app.wasm': 'compiled',
};

test('a source edit or changed compiled asset invalidates the Playwright build', async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), 'rudiment-build-'));
  const run = (command, args) => execFileSync(command, args, { cwd: root, stdio: 'pipe', env: gitEnv });
  try {
    await gitInit(root);
    await writeTree(root, {
      'source.txt': 'current source\n',
      '.gitignore': 'dist/\n',
      ...distFiles,
    });
    run('git', ['add', 'source.txt', '.gitignore']);
    run('git', ['commit', '-qm', 'base']);

    run('node', [script, 'record']);
    run('node', [script, 'verify']);

    await writeFile(path.join(root, 'source.txt'), 'changed source\n');
    assert.throws(() => run('node', [script, 'verify']), /A fresh production build is required/);
    await writeFile(path.join(root, 'source.txt'), 'current source\n');

    await writeFile(path.join(root, 'dist/app.wasm'), 'stale binary');
    assert.throws(() => run('node', [script, 'verify']), /A fresh production build is required/);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test('test-only edits reuse the build while build-input, untracked and deleted changes invalidate it', async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), 'rudiment-reuse-'));
  const run = (command, args) => execFileSync(command, args, { cwd: root, stdio: 'pipe', env: gitEnv });
  try {
    await gitInit(root);
    await writeTree(root, {
      'web/main.js': 'export const app = 1;\n',
      'tests/example.spec.ts': 'test("only", () => {});\n',
      'Cargo.toml': '[package]\nname = "demo"\n',
      ...distFiles,
    });
    run('git', ['add', 'web', 'tests', 'Cargo.toml']);
    run('git', ['commit', '-qm', 'base']);

    run('node', [script, 'record']);

    // Test-only edits and untracked test-only files must not invalidate the
    // production build.
    await writeFile(path.join(root, 'tests', 'example.spec.ts'), 'test("changed", () => {});\n');
    await writeTree(root, { 'tests/nested/extra.spec.ts': '// untracked test-only file\n' });
    run('node', [script, 'verify']);
    await rm(path.join(root, 'tests', 'nested'), { recursive: true, force: true });

    // Tracked build-input edits, untracked build-input additions and tracked
    // deletions must invalidate the build.
    await writeFile(path.join(root, 'web', 'main.js'), 'export const app = 2;\n');
    assert.throws(() => run('node', [script, 'verify']), /A fresh production build is required/);
    await writeFile(path.join(root, 'web', 'main.js'), 'export const app = 1;\n');

    await writeFile(path.join(root, 'web', 'extra.css'), 'body { color: red }\n');
    assert.throws(() => run('node', [script, 'verify']), /A fresh production build is required/);
    await rm(path.join(root, 'web', 'extra.css'));

    await rm(path.join(root, 'Cargo.toml'));
    assert.throws(() => run('node', [script, 'verify']), /A fresh production build is required/);
    await writeFile(path.join(root, 'Cargo.toml'), '[package]\nname = "demo"\n');
    run('node', [script, 'verify']);

    // Missing or altered outputs must invalidate the build.
    await rm(path.join(root, 'dist', 'app.wasm'));
    assert.throws(() => run('node', [script, 'verify']), /A fresh production build is required/);
    await writeTree(root, { 'dist/app.wasm': 'compiled' });
    await rm(path.join(root, 'dist', 'index.html'));
    assert.throws(() => run('node', [script, 'verify']), /A fresh production build is required/);
    await writeTree(root, { 'dist/index.html': '<html></html>' });
    run('node', [script, 'verify']);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test('ensure reuses a verified build and strictly fails skip-build on stale or missing assets', async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), 'rudiment-ensure-'));
  const run = (args, env = {}) =>
    execFileSync('node', [script, ...args], { cwd: root, stdio: 'pipe', env: { ...gitEnv, ...env } });
  try {
    await gitInit(root);
    // No marker at all: strict skip-build must fail instead of silently passing.
    assert.throws(() => run(['ensure'], { RUDIMENT_E2E_SKIP_BUILD: '1' }), /A fresh production build is required/);

    await writeTree(root, { 'source.txt': 'current source\n', ...distFiles });
    run(['record']);
    const reused = run(['ensure']);
    assert.match(reused.toString(), /Reusing verified production build/);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test('ensure falls back to rebuilding when the recorded build is stale', async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), 'rudiment-rebuild-'));
  const run = (args, env = {}) =>
    execFileSync('node', [script, ...args], { cwd: root, stdio: 'pipe', env: { ...gitEnv, ...env } });
  try {
    await gitInit(root);
    await writeTree(root, {
      'source.txt': 'stale source\n',
      'package.json': JSON.stringify({ name: 'fixture', private: true, scripts: { build: 'node fixture-build.mjs' } }),
      'fixture-build.mjs': [
        "import { mkdir, writeFile } from 'node:fs/promises';",
        "import { execFileSync } from 'node:child_process';",
        "await mkdir('dist/public', { recursive: true });",
        "await writeFile('dist/index.html', '<html>rebuilt</html>');",
        "await writeFile('dist/public/bridge.js', 'bridge');",
        "await writeFile('dist/app.wasm', 'compiled');",
        `execFileSync('node', [${JSON.stringify(script)}, 'record'], { stdio: 'inherit' });`,
        '',
      ].join('\n'),
      ...distFiles,
    });
    // Record while the fixture source is stale, then edit a build input.
    run(['record']);
    await writeFile(path.join(root, 'source.txt'), 'changed source\n');

    const ensured = run(['ensure']);
    assert.match(ensured.toString(), /Rebuilding production assets/);
    assert.equal(await readFile(path.join(root, 'dist/index.html'), 'utf8'), '<html>rebuilt</html>');
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test('ensure preserves the production build failure exit status', async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), 'rudiment-failure-'));
  const run = (args, env = {}) =>
    execFileSync('node', [script, ...args], { cwd: root, stdio: 'pipe', env: { ...gitEnv, ...env } });
  try {
    await gitInit(root);
    await writeTree(root, {
      'source.txt': 'current source\n',
      'package.json': JSON.stringify({
        name: 'fixture',
        private: true,
        scripts: { build: 'node -e "process.exit(3)"' },
      }),
      ...distFiles,
    });
    run(['record']);
    await writeFile(path.join(root, 'source.txt'), 'changed source\n');
    assert.throws(() => run(['ensure']), /Production build failed with exit status 3/);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
