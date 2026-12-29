import { execFile, spawn } from 'node:child_process';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { browserProjects, chromeShardSpecs } from './browser-shards.mjs';
import { evidenceFileName, recordEvidence } from './browser-evidence.mjs';
import { accessibilitySuites, browserSuites, jsUnitTests } from './suites.mjs';
import {
  acquireQaLock,
  gateCacheKey,
  headTree,
  readGateCache,
  recordGateCache,
  releaseQaLock,
  worktreeIsClean,
} from './gate-state.mjs';

const checks = {
  eslint: { label: 'JavaScript/TypeScript lint', command: 'npm', args: ['run', 'lint'] },
  format: { label: 'Repository formatting', command: 'npm', args: ['run', 'format:check'] },
  'rust-fmt': { label: 'Rust formatting', command: 'cargo', args: ['fmt', '--all', '--', '--check'] },
  'rust-check': {
    label: 'Rust static check',
    command: 'cargo',
    args: ['check', '--workspace', '--all-targets', '--locked'],
  },
  'rust-clippy': {
    label: 'Rust Clippy pedantic ratchet',
    command: 'node',
    args: ['scripts/qa/ratchet.mjs', 'clippy-pedantic'],
  },
  'file-size': {
    label: 'File-size ratchet',
    command: 'node',
    args: ['scripts/qa/ratchet.mjs', 'file-size'],
  },
  unit: { label: 'Rust unit and integration tests', command: 'cargo', args: ['test', '--workspace', '--locked'] },
  'js-unit': {
    label: 'JavaScript unit tests',
    command: 'node',
    args: ['--test', ...jsUnitTests],
  },
  build: { label: 'Production WASM/browser build', command: 'npm', args: ['run', 'build'] },
  'npm-audit': {
    label: 'npm dependency audit',
    command: 'npm',
    args: ['audit', '--audit-level=high'],
  },
  'cargo-audit': {
    label: 'RustSec dependency audit',
    command: 'cargo',
    args: ['audit'],
    missingHint: 'Install it with `cargo install cargo-audit --locked`.',
  },
  browser: {
    label: 'Browser correctness tests',
    command: 'npx',
    args: ['playwright', 'test', ...browserSuites, '--output=test-results/browser'],
    dependsOn: ['build'],
  },
  a11y: {
    label: 'WCAG accessibility automation',
    command: 'npx',
    args: ['playwright', 'test', ...accessibilitySuites, '--output=test-results/a11y'],
    dependsOn: ['build'],
  },
  performance: {
    label: 'Fast performance absolute gates and diagnostics',
    command: 'npm',
    args: ['run', 'perf:fast:measure'],
    dependsOn: ['build'],
  },
};

const profiles = {
  quick: ['eslint', 'format', 'rust-fmt', 'rust-check', 'rust-clippy', 'file-size'],
  unit: ['unit', 'js-unit'],
  security: ['npm-audit', 'cargo-audit'],
  browser: ['build', 'browser'],
  a11y: ['build', 'a11y'],
  performance: ['build', 'performance'],
  'pre-push': ['eslint', 'format', 'rust-fmt', 'rust-check', 'rust-clippy', 'file-size', 'unit', 'js-unit', 'build'],
  full: [
    'eslint',
    'format',
    'rust-fmt',
    'rust-check',
    'rust-clippy',
    'file-size',
    'unit',
    'js-unit',
    'build',
    'npm-audit',
    'cargo-audit',
    'browser',
    'a11y',
    'performance',
  ],
};

const profile = process.argv[2] ?? 'quick';
const checksArgument = process.argv.find((value) => value.startsWith('--checks='));
const requested = checksArgument
  ? checksArgument.slice('--checks='.length).split(',').filter(Boolean)
  : profiles[profile];
if (!requested) {
  console.error(`Unknown QA profile: ${profile}. Available profiles: ${Object.keys(profiles).join(', ')}`);
  process.exit(2);
}
for (const name of requested) {
  if (!checks[name]) {
    console.error(`Unknown QA check: ${name}`);
    process.exit(2);
  }
}

const skipBuild = process.argv.includes('--skip-build');
const selected = requested.filter((name) => !(skipBuild && name === 'build'));
const gateMode = process.argv.includes('--fail-fast');
const playwrightWorkers = process.env.RUDIMENT_PLAYWRIGHT_WORKERS;
if (
  playwrightWorkers !== undefined &&
  (!/^[1-9]\d*$/.test(playwrightWorkers) || !Number.isSafeInteger(Number(playwrightWorkers)))
) {
  throw new Error('RUDIMENT_PLAYWRIGHT_WORKERS must be a positive safe integer.');
}

// Browser suites run as one of the hosted validation roles: a Chrome shard
// (`--chrome-shard=<n>`), a single Playwright project (`--project=<name>`) or
// the complete suite. Every role records exactly-once coverage evidence in
// `quality-results/browser-evidence.json` for the required-check aggregate.
function playwrightInvocation(name) {
  const browser = name === 'browser';
  if (!browser && name !== 'a11y') return null;
  const shardArgument = process.argv.find((value) => value.startsWith('--chrome-shard='));
  const projectArgument = process.argv.find((value) => value.startsWith('--project='));
  const shard = shardArgument ? Number(shardArgument.slice('--chrome-shard='.length)) : null;
  if (shardArgument && !browser) throw new Error('--chrome-shard applies only to the browser suite.');
  const projects = projectArgument ? projectArgument.slice('--project='.length).split(',').filter(Boolean) : null;
  if (projects && !projects.every((project) => Object.values(browserProjects).includes(project))) {
    throw new Error(`Unknown Playwright project in ${projectArgument}.`);
  }
  const suitesArgument = process.argv.find((value) => value.startsWith('--suites='));
  const suiteMode = suitesArgument?.slice('--suites='.length) ?? (browser ? 'browser' : 'accessibility');
  if (!['browser', 'accessibility', 'all'].includes(suiteMode)) {
    throw new Error(`Unknown --suites value ${JSON.stringify(suiteMode)}; expected browser, accessibility or all.`);
  }
  if (shardArgument && suiteMode !== 'browser')
    throw new Error('--chrome-shard runs the registered browser suite only.');
  // The WebKit job repeats the accessibility suite on Safari's engine, so a
  // single-project WebKit invocation may select every registered suite.
  const role = shardArgument
    ? 'chrome'
    : projects?.length === 1 && projects[0] === browserProjects.webkit
      ? 'webkit'
      : browser
        ? 'full'
        : 'accessibility';
  const suites = shardArgument
    ? chromeShardSpecs(shard)
    : suiteMode === 'all'
      ? [...browserSuites, ...accessibilitySuites]
      : suiteMode === 'browser'
        ? browserSuites
        : accessibilitySuites;
  // A shard is Chrome-only even on a machine where WebKit is installed, so
  // the filter must reach the command, not only the recorded evidence.
  const effectiveProjects = projects ?? (shardArgument ? [browserProjects.chrome] : null);
  return {
    role,
    shard,
    projects: effectiveProjects,
    suites,
    report: path.join(resultDirectory, `${name}-report.json`),
    args: [
      'playwright',
      'test',
      ...suites,
      `--output=test-results/${name}`,
      '--reporter=list,json',
      ...(effectiveProjects ? [`--project=${effectiveProjects.join(',')}`] : []),
      ...(playwrightWorkers ? [`--workers=${playwrightWorkers}`] : []),
    ],
  };
}

const resultDirectory = path.resolve('quality-results');
const logDirectory = path.join(resultDirectory, 'logs');
await mkdir(logDirectory, { recursive: true });

const lock = await acquireQaLock();
if (!lock.acquired) {
  console.error(
    `Another QA run is active in this worktree: ${lock.activeDescription}\nLock: ${path.relative(process.cwd(), lock.lockPath)}`,
  );
  process.exit(1);
}

let cacheHit = false;
let cacheTree = null;
const startedAt = new Date();
const results = [];
const cacheKey = gateCacheKey(profile, selected);

if (gateMode && worktreeIsClean()) {
  cacheTree = headTree();
  const cache = await readGateCache();
  if (cache[cacheKey]?.tree === cacheTree) {
    cacheHit = true;
    results.push({
      name: '__cache__',
      label: `${profile} gate cache`,
      status: 'passed',
      mandatory: true,
      durationMs: 0,
      reason: `Cache hit for HEAD^{tree} ${cacheTree}.`,
    });
  }
}

const tail = (value, lines = 30) => value.trim().split('\n').slice(-lines).join('\n');

for (const name of cacheHit ? [] : selected) {
  const check = checks[name];
  const dependencyFailure = check.dependsOn?.find(
    (dependency) =>
      selected.includes(dependency) && results.find((result) => result.name === dependency)?.status !== 'passed',
  );
  if (dependencyFailure) {
    results.push({
      name,
      label: check.label,
      status: 'skipped',
      mandatory: true,
      durationMs: 0,
      reason: `Required check ${dependencyFailure} did not pass.`,
    });
    console.log(`SKIP ${check.label} (dependency ${dependencyFailure} failed)`);
    continue;
  }

  const checkStarted = Date.now();
  const playwright = playwrightInvocation(name);
  const args = playwright ? playwright.args : check.args;
  const scope = playwright
    ? `${playwright.role}${playwright.shard ? ` shard ${playwright.shard}` : ''}${playwright.projects ? ` [${playwright.projects.join(',')}]` : ''}`
    : '';
  if (!gateMode) console.log(`RUN  ${check.label}${scope ? ` (${scope})` : ''}`);
  // Stream subprocess output live (visible in CI while long checks run) and
  // accumulate the same text for the per-check log file.
  const execution = await new Promise((resolve) => {
    const child = spawn(check.command, args, {
      cwd: process.cwd(),
      env: {
        ...process.env,
        CI: process.env.CI ?? '1',
        FORCE_COLOR: '0',
        ...(playwright ? { PLAYWRIGHT_JSON_OUTPUT_NAME: playwright.report } : {}),
        ...(name === 'browser' || name === 'a11y' ? { RUDIMENT_E2E_SKIP_BUILD: '1' } : {}),
      },
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let collected = '';
    const forward = (chunk) => {
      const text = chunk.toString();
      collected += text;
      if (!gateMode) process.stdout.write(text);
    };
    child.stdout?.on('data', forward);
    child.stderr?.on('data', forward);
    child.on('error', (error) => resolve({ status: null, error, output: collected }));
    child.on('close', (status) => resolve({ status, error: null, output: collected }));
  });
  const output = execution.output;
  const logPath = path.join(logDirectory, `${name}.log`);
  await writeFile(logPath, output);
  // Recorded even after a failed run so the uploaded diagnostics show what
  // did and did not execute; it can only turn a passing run into a failure.
  let coverage;
  if (playwright) {
    coverage = await recordCoverage(playwright);
    if (coverage.evidence) {
      // A single process may run several Playwright checks (qa:full runs the
      // browser and accessibility suites), so keep every role's record: the
      // file holds an array and each role/shard replaces only its own entry.
      const file = path.join(resultDirectory, evidenceFileName);
      const previous = await readFile(file, 'utf8')
        .then((text) => {
          const parsed = JSON.parse(text);
          return Array.isArray(parsed) ? parsed : [parsed];
        })
        .catch(() => []);
      const entry = coverage.evidence;
      const kept = previous.filter(
        (record) => record?.role !== entry.role || (entry.role === 'chrome' && record.shard !== entry.shard),
      );
      await writeFile(file, `${JSON.stringify([...kept, entry], null, 2)}\n`);
    }
  }
  const passed = execution.status === 0 && !execution.error && !coverage?.error;
  const reason = execution.error
    ? `${execution.error.message}${check.missingHint ? ` ${check.missingHint}` : ''}`
    : passed
      ? undefined
      : coverage?.error && execution.status === 0
        ? `Coverage evidence is incomplete: ${coverage.error}`
        : `Exited with status ${execution.status ?? 'unknown'}.`;
  results.push({
    name,
    label: check.label,
    status: passed ? 'passed' : 'failed',
    mandatory: true,
    durationMs: Date.now() - checkStarted,
    // The command that actually ran: a browser check may have been narrowed
    // to one shard, project or suite, and latest.json is read first when
    // diagnosing a failed leg.
    command: [check.command, ...args].join(' '),
    log: path.relative(process.cwd(), logPath),
    ...(reason ? { reason } : {}),
  });
  console.log(`${passed ? 'PASS' : 'FAIL'} ${check.label} (${((Date.now() - checkStarted) / 1000).toFixed(1)}s)`);
  if (gateMode && !passed) {
    console.error(`Log: ${path.relative(process.cwd(), logPath)}`);
  }
  if (!passed && output.trim()) console.error(tail(output));
  if (!passed && reason) console.error(reason);
  if (gateMode && !passed) {
    break;
  }
}

async function recordCoverage({ role, shard, projects, suites, report }) {
  try {
    // The intended list always covers every registered suite and project of
    // this checkout, so the aggregate can compare jobs whose environments
    // register different browsers.
    const listed = await new Promise((resolve, reject) => {
      execFile(
        'npx',
        ['playwright', 'test', ...browserSuites, ...accessibilitySuites, '--list', '--reporter=json'],
        { env: { ...process.env, FORCE_COLOR: '0' }, maxBuffer: 64 << 20 },
        (error, stdout) => (error ? reject(error) : resolve(stdout)),
      );
    });
    const evidence = recordEvidence({
      role,
      shard,
      projects,
      suites,
      listReport: JSON.parse(listed),
      report: JSON.parse(await readFile(report, 'utf8')),
    });
    console.log(`Coverage evidence (${role}): ${evidence.executed.length} project/test combinations executed.`);
    return { evidence };
  } catch (error) {
    console.error(`Coverage evidence could not be recorded: ${error.message}`);
    return { error: error.message };
  }
}

const failed = results.filter((result) => result.status === 'failed');
const skippedMandatory = results.filter((result) => result.mandatory && result.status === 'skipped');
const finishedAt = new Date();
const report = {
  schemaVersion: 1,
  profile,
  startedAt: startedAt.toISOString(),
  finishedAt: finishedAt.toISOString(),
  durationMs: finishedAt - startedAt,
  environment: { platform: process.platform, arch: process.arch, node: process.version, release: os.release() },
  gate: failed.length === 0 && skippedMandatory.length === 0 ? 'passed' : 'failed',
  results,
};

const icon = (status) => ({ passed: 'PASS', failed: 'FAIL', skipped: 'SKIP' })[status] ?? status.toUpperCase();
const markdown = [
  `# Rudiment QA report — ${profile}`,
  '',
  `Overall gate: **${report.gate.toUpperCase()}**`,
  '',
  `Duration: ${(report.durationMs / 1000).toFixed(1)}s`,
  '',
  '| Check | Result | Duration | Diagnostic |',
  '|---|---:|---:|---|',
  ...results.map(
    (result) =>
      `| ${result.label} | ${icon(result.status)} | ${(result.durationMs / 1000).toFixed(1)}s | ${result.reason ?? result.log ?? ''} |`,
  ),
  '',
  `Generated ${finishedAt.toISOString()}.`,
  '',
].join('\n');

await writeFile(path.join(resultDirectory, 'latest.json'), `${JSON.stringify(report, null, 2)}\n`);
await writeFile(path.join(resultDirectory, 'latest.md'), markdown);
if (process.env.GITHUB_STEP_SUMMARY) await writeFile(process.env.GITHUB_STEP_SUMMARY, markdown, { flag: 'a' });

if (cacheHit) {
  console.log(`\nQA PASS: cached for unchanged HEAD^{tree} ${cacheTree}.`);
} else {
  console.log(
    `\nQA ${report.gate.toUpperCase()}: ${results.filter((result) => result.status === 'passed').length} passed, ${failed.length} failed, ${results.filter((result) => result.status === 'skipped').length} skipped.`,
  );
}
console.log(`Reports: quality-results/latest.{json,md}`);
if (report.gate === 'passed' && gateMode && worktreeIsClean()) {
  await recordGateCache(cacheKey, headTree());
}
await releaseQaLock(lock.lockPath);
if (report.gate !== 'passed') process.exitCode = 1;
