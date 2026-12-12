import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { browserMajor, compareEnvironment } from '../../scripts/performance/compatibility.mjs';

const root = fileURLToPath(new URL('../..', import.meta.url));
const compareScript = path.join(root, 'scripts', 'performance', 'compare.mjs');

const metric = (p95, samples = 30) => ({ samples, p50: p95, p95, p99: p95, max: p95 });

function report({
  platform = 'linux',
  arch = 'x64',
  cpuModel = 'Test CPU',
  browser = { channel: 'chrome', version: '158.0.1.2' },
  metrics = {},
} = {}) {
  return {
    schemaVersion: 1,
    tier: 'fast',
    environment: { platform, arch, cpuModel, browser },
    scenarios: [{ fixture: { id: 'small', expectedOnsets: 64 }, repeat: 1 }],
    metrics: {
      midi_callback_ms: metric(1),
      score_update_ms: metric(4),
      notation_render_ms: metric(10, 5),
      midi_event_to_paint_ms: metric(8, 20),
      ...metrics,
    },
  };
}

async function compare(baseline, current) {
  const directory = await mkdtemp(path.join(os.tmpdir(), 'rudiment-compare-'));
  try {
    const baselinePath = path.join(directory, 'baseline.json');
    const currentPath = path.join(directory, 'current.json');
    await writeFile(baselinePath, JSON.stringify(baseline));
    await writeFile(currentPath, JSON.stringify(current));
    return spawnSync(process.execPath, [compareScript, baselinePath, currentPath, '--enforce'], {
      cwd: root,
      encoding: 'utf8',
    });
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
}

test('browser major accepts structured metadata and legacy Chrome user agents but not Playwright revisions', () => {
  assert.equal(browserMajor({ channel: 'chrome', version: '158.0.1.2' }), '158');
  assert.equal(browserMajor({ major: 157 }), '157');
  assert.equal(browserMajor('Mozilla/5.0 Chrome/158.0.1.2 Safari/537.36'), '158');
  assert.equal(browserMajor('/Users/rowan/.../chromium-1194/chrome-mac/Chromium.app/Contents/MacOS/Chromium'), null);
  assert.equal(browserMajor(undefined), null);
});

test('environment compatibility requires platform, architecture, browser major and workload match, and compares known CPU identity', () => {
  const baseline = report().environment;
  assert.equal(compareEnvironment(baseline, report().environment).comparable, true);
  assert.match(
    compareEnvironment(
      baseline,
      report({ browser: { channel: 'chrome', version: '157.0.1.2' } }).environment,
    ).reasons.join(),
    /browser major differs/,
  );
  assert.match(
    compareEnvironment(baseline, report({ platform: 'darwin', arch: 'arm64' }).environment).reasons.join(),
    /platform differs.*architecture differs/,
  );
  assert.match(
    compareEnvironment(baseline, report({ cpuModel: 'Slower CPU' }).environment).reasons.join(),
    /CPU model differs \(Test CPU versus Slower CPU\)/,
  );
  assert.equal(
    compareEnvironment({ ...baseline, cpuModel: undefined }, report().environment).comparable,
    true,
    'a baseline without CPU identity is not a proven mismatch',
  );
  assert.match(
    compareEnvironment(baseline, report().environment, { matchingWorkloads: false }).reasons.join(),
    /scenario workloads differ/,
  );
  assert.match(
    compareEnvironment(
      { ...baseline, browser: '/Users/rowan/.../chromium-1194/chrome-mac/Chromium.app/Contents/MacOS/Chromium' },
      report().environment,
    ).reasons.join(),
    /baseline browser major is unknown/,
  );
});

test('the checked-in fast baseline records CPU identity so matching hardware enforces relative checks', async () => {
  const baseline = JSON.parse(await readFile(path.join(root, 'tests', 'performance', 'baseline.json'), 'utf8'));
  assert.equal(typeof baseline.environment.browser, 'object');
  assert.notEqual(browserMajor(baseline.environment.browser), null);
  assert.equal(baseline.environment.platform, 'linux');
  assert.equal(baseline.environment.arch, 'x64');
  assert.equal(typeof baseline.environment.cpuModel, 'string');
  assert.notEqual(baseline.environment.cpuModel.length, 0);
  // Matching hardware enforces the relative gate; a different CPU keeps it
  // diagnostic instead of reporting machine speed as a regression.
  assert.deepEqual(compareEnvironment(baseline.environment, baseline.environment).reasons, []);
  assert.match(
    compareEnvironment(baseline.environment, {
      ...baseline.environment,
      cpuModel: 'Slower CPU',
    }).reasons.join(),
    /CPU model differs/,
  );
});

test('a deliberately regressed compatible sample fails the enforced relative check', async () => {
  const result = await compare(report(), report({ metrics: { midi_callback_ms: metric(2) } }));
  assert.equal(result.status, 1, result.stdout + result.stderr);
  assert.match(result.stderr, /midi_callback_ms regressed 100\.0%/);
});

test('an incompatible sample reports relative checks as diagnostic while absolute budgets stay enforced', async () => {
  const incompatible = await compare(
    report({ browser: { channel: 'chrome', version: '157.0.1.2' } }),
    report({ metrics: { midi_callback_ms: metric(2) } }),
  );
  assert.equal(incompatible.status, 0, incompatible.stdout + incompatible.stderr);
  assert.match(incompatible.stdout, /Relative regression checks are diagnostic only: browser major differs/);
  assert.doesNotMatch(incompatible.stderr, /regressed/);

  const absolute = await compare(
    report({ browser: { channel: 'chrome', version: '157.0.1.2' } }),
    report({ metrics: { midi_callback_ms: metric(2.5) } }),
  );
  assert.equal(absolute.status, 1, absolute.stdout + absolute.stderr);
  assert.match(absolute.stderr, /midi_callback_ms p95 2\.50 ms exceeds 2 ms/);
  assert.doesNotMatch(absolute.stderr, /regressed/);
});
