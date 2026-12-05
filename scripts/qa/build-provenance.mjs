import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFile, readdir, writeFile } from 'node:fs/promises';
import path from 'node:path';

const marker = path.resolve('dist/.rudiment-build.json');
// Git exports repository-local variables while running hooks. They must not
// override the checkout (or a separate clean worktree) inspected here.
const gitEnv = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_')));

// Only demonstrably non-build inputs are excluded; every other tracked or
// untracked file is fingerprinted, so an unknown or unexpected input still
// invalidates the build (fail closed). Changing one of these patterns must be
// justified against the build inputs (fixtures generation, bundler, Trunk):
// they cover test-only specs and harnesses, CI configuration, documentation
// and generated QA diagnostics. None of them participate in `npm run build`
// (fixtures + esbuild bundle + `trunk build --release --locked=true`).
const NON_BUILD_INPUTS = [
  /^tests\//, // Playwright specs, unit tests, reference engravings
  /^\.github\//, // CI workflows, actions and templates
  /^docs\//, // documentation
  /^[^/]+\.md$/, // root-level documentation
  /^playwright\.config\.ts$/, // test-runner configuration
  /^scripts\/qa\//, // QA tooling (including this fingerprint)
  /^scripts\/performance\//, // performance harness
  /^(quality-results|performance-results|test-results)\//, // generated diagnostics
  /^dist\/\.rudiment-build\.json$/, // this fingerprint's own marker
];

const isNonBuildInput = (file) => NON_BUILD_INPUTS.some((pattern) => pattern.test(file));

async function sourceFingerprint() {
  const git = (...args) => execFileSync('git', args, { encoding: 'buffer', env: gitEnv });
  const tracked = git('ls-files', '-z').toString().split('\0').filter(Boolean).sort();
  const untracked = git('ls-files', '--others', '--exclude-standard', '-z')
    .toString()
    .split('\0')
    .filter(Boolean)
    .sort();
  const hash = createHash('sha256');
  const digest = (value) => hash.update(value).update('\0');
  for (const file of [...tracked, ...untracked]) {
    if (isNonBuildInput(file)) continue;
    digest(`path:${file}`);
    let content;
    try {
      content = await readFile(file);
    } catch (error) {
      if (error.code === 'ENOENT') {
        digest('deleted'); // tracked deletion (or untracked file removed meanwhile)
        continue;
      }
      throw error;
    }
    digest(content.length.toString(16)); // length guard keeps contents unambiguous
    digest(content);
  }
  return hash.digest('hex');
}

async function builtOutputs() {
  const files = [];
  async function visit(directory) {
    for (const entry of await readdir(directory, { withFileTypes: true })) {
      const file = path.join(directory, entry.name);
      if (file === marker) continue;
      if (entry.isDirectory()) await visit(file);
      else if (entry.isFile()) files.push(file);
      else throw new Error(`Unexpected build output type: ${file}`);
    }
  }
  await visit(path.resolve('dist'));
  const outputs = {};
  for (const file of files.sort()) {
    outputs[path.relative(process.cwd(), file)] = createHash('sha256')
      .update(await readFile(file))
      .digest('hex');
  }
  if (
    !outputs['dist/index.html'] ||
    !outputs['dist/public/bridge.js'] ||
    !files.some((file) => file.endsWith('.wasm'))
  ) {
    throw new Error('required production assets are missing');
  }
  return outputs;
}

export async function verifyBuild() {
  let recorded;
  try {
    recorded = JSON.parse(await readFile(marker, 'utf8'));
    const current = { source: await sourceFingerprint(), outputs: await builtOutputs() };
    if (JSON.stringify(recorded) !== JSON.stringify(current)) throw new Error('build inputs or outputs changed');
  } catch (error) {
    throw new Error(`A fresh production build is required: ${error.message}. Run npm run build.`, {
      cause: error,
    });
  }
}

async function ensureBuild() {
  const skipBuild = process.env.RUDIMENT_E2E_SKIP_BUILD === '1';
  try {
    await verifyBuild();
    console.log(
      `Reusing verified production build (${skipBuild ? 'strict skip-build' : 'inputs and outputs unchanged'}).`,
    );
  } catch (error) {
    if (skipBuild) throw error; // stale or missing assets must fail, never silently pass
    console.log(`Rebuilding production assets: ${error.message}`);
    try {
      execFileSync('npm', ['run', 'build'], { stdio: 'inherit' });
    } catch (buildError) {
      const status = typeof buildError.status === 'number' ? buildError.status : 'unknown';
      throw new Error(`Production build failed with exit status ${status}.`, { cause: buildError });
    }
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === import.meta.filename) {
  const mode = process.argv[2];
  if (mode === 'record') {
    await writeFile(
      marker,
      `${JSON.stringify({ source: await sourceFingerprint(), outputs: await builtOutputs() })}\n`,
    );
  } else if (mode === 'verify') {
    await verifyBuild();
  } else if (mode === 'ensure') {
    await ensureBuild();
  } else {
    throw new Error('Expected record, verify or ensure');
  }
}
