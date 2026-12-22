// Exactly-once coverage evidence for the browser validation jobs.
//
// Each browser job records what the checkout's Playwright configuration
// intends to run (`npx playwright test --list --reporter=json`; the Chrome
// project matches every spec, so its view is identical in every job, while a
// job whose runner has WebKit installed also lists the WebKit project) and
// what its own Playwright JSON report shows actually ran. The job fails when its own slice is incomplete; the required-check
// aggregate combines the records and passes only when the union of executed
// tests equals the intended set, each exactly once.
import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { browserProjects, chromeShardCount, chromeShardSpecs } from './browser-shards.mjs';
import { accessibilitySuites } from './suites.mjs';

export const evidenceRoles = ['chrome', 'webkit', 'accessibility', 'full'];
export const evidenceFileName = 'browser-evidence.json';

// Stable identity of one project/test combination: spec location plus the
// full title path. The same spec evaluated in two projects differs only by
// its project name.
export function testKey({ project, file, line, column, titles }) {
  return `${project}|${file}:${line}:${column}|${titles.join(' › ')}`;
}

export function parseKey(key) {
  const projectEnd = key.indexOf('|');
  const locationEnd = key.indexOf('|', projectEnd + 1);
  if (projectEnd <= 0 || locationEnd === -1) return null;
  // Playwright reports spec locations relative to `testDir` as file:line:column.
  const [file] = key.slice(projectEnd + 1, locationEnd).split(/:(?=\d+:\d+$)/);
  return {
    project: key.slice(0, projectEnd),
    file: `tests/e2e/${file}`,
    titles: key.slice(locationEnd + 1),
  };
}

// The JSON report nests one root suite per file and one level per describe
// block; only describe titles belong in a test's title path.
function visit(suite, titles, depth, visitSpec) {
  const nextTitles = depth === 0 ? titles : [...titles, suite.title];
  for (const spec of suite.specs ?? []) visitSpec(spec, suite.file, [...nextTitles, spec.title]);
  for (const child of suite.suites ?? []) visit(child, nextTitles, depth + 1, visitSpec);
}

// `npx playwright test --list --reporter=json`: every intended combination.
export function intendedTests(listReport) {
  const tests = [];
  for (const root of listReport.suites ?? []) {
    visit(root, [], 0, (spec, file, titles) => {
      for (const testCase of spec.tests ?? []) {
        tests.push(testKey({ project: testCase.projectName, file, line: spec.line, column: spec.column, titles }));
      }
    });
  }
  return tests.sort();
}

// Playwright's per-test outcome is `expected`, `unexpected`, `flaky` or
// `skipped`; the last attempt's result carries the concrete status. Normalise
// both to passed/skipped or a failure name the aggregate refuses.
// Use the outcome rather than the last attempt so `test.fail()` is judged by
// what it promised: an expected failure is covered, an unexpected pass is not.
const normalizeStatus = (testCase) => {
  if (testCase.status === 'skipped' || testCase.expectedStatus === 'skipped') return 'skipped';
  return { expected: 'passed', unexpected: 'failed', flaky: 'flaky' }[testCase.status] ?? 'missing';
};

// A Playwright JSON report of an executed run: every reported combination
// with its final status.
export function executedTests(report) {
  const tests = [];
  for (const root of report.suites ?? []) {
    visit(root, [], 0, (spec, file, titles) => {
      for (const testCase of spec.tests ?? []) {
        const status = normalizeStatus(testCase);
        tests.push({
          key: testKey({ project: testCase.projectName, file, line: spec.line, column: spec.column, titles }),
          status,
        });
      }
    });
  }
  return tests.sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
}

// The combinations a job role owns.
export function roleSlice(role, { shard = null, projects = null } = {}) {
  const { chrome, webkit } = browserProjects;
  const accessibilityFiles = new Set(accessibilitySuites);
  const shardFiles = role === 'chrome' ? new Set(chromeShardSpecs(shard)) : null;
  // An explicit `--project` filter narrows the role; without one the job ran
  // every project its environment registered.
  const projectFilter = projects?.length ? new Set(projects) : null;
  return (key) => {
    const parsed = parseKey(key);
    if (!parsed || (projectFilter && !projectFilter.has(parsed.project))) return false;
    switch (role) {
      case 'chrome':
        return parsed.project === chrome && shardFiles.has(parsed.file);
      case 'webkit':
        return parsed.project === webkit;
      case 'accessibility':
        return accessibilityFiles.has(parsed.file);
      case 'full':
        return true;
      default:
        return false;
    }
  };
}

// Build one job's record. Throws when the job ran anything outside its slice,
// skipped part of its slice, or (for the WebKit role) when the checkout
// registers no WebKit project, which is how a missing browser would
// otherwise silently remove coverage.
//
// `intended` is the checkout's complete list for every project the job's
// environment registers (a Chrome-only runner cannot see WebKit), so the
// aggregate compares the union across jobs. `suites` narrows what this job is
// expected and allowed to execute.
export function recordEvidence({ role, shard = null, projects = null, suites = null, listReport, report }) {
  if (!evidenceRoles.includes(role)) throw new Error(`Unknown browser evidence role: ${JSON.stringify(role)}.`);
  if (role === 'chrome' && !Number.isInteger(shard)) {
    throw new Error('A Chrome shard record requires its shard index.');
  }
  const intended = intendedTests(listReport);
  const executed = executedTests(report);
  const owned = roleSlice(role, { shard, projects });
  const intendedSet = new Set(intended);
  const registered = new Set(intended.map((key) => parseKey(key)?.project));
  if (!registered.has(browserProjects.chrome)) throw new Error('The checkout registers no Chrome project.');
  // A WebKit job in a checkout without a WebKit installation would collect
  // nothing and still exit successfully; refuse instead of losing coverage.
  // The `full` role is the documented Chrome-only local setup (QA.md), so it
  // records whatever that checkout registers.
  if (role === 'webkit' && !registered.has(browserProjects.webkit)) {
    throw new Error(
      'No WebKit project is registered: the WebKit browser is missing, so WebKit coverage would silently disappear.',
    );
  }

  const duplicate = executed.find((test, index) => executed.findIndex((other) => other.key === test.key) !== index);
  if (duplicate)
    throw new Error(`The Playwright report contains a duplicate project/test combination: ${duplicate.key}.`);

  const inSuites = (key) => !suites || suites.includes(parseKey(key).file);
  // A registered suite that collects nothing (a testIgnore, a narrowed
  // testMatch) would otherwise vanish without a trace: its absence from the
  // intended list looks exactly like a suite that never existed.
  for (const file of suites ?? []) {
    if (!intended.some((key) => parseKey(key).file === file)) {
      throw new Error(`Registered suite ${file} collected no tests; refusing silently missing coverage.`);
    }
  }
  const outside = executed.filter((test) => !intendedSet.has(test.key) || !owned(test.key) || !inSuites(test.key));
  if (outside.length) {
    throw new Error(`The ${role} job executed ${outside.length} test(s) outside its slice: ${outside[0].key}.`);
  }

  // The WebKit job must run every WebKit-matching test of the checkout, even
  // if a future project testMatch names a spec outside the suites passed in.
  const expected = (key) => owned(key) && (role === 'webkit' || inSuites(key));
  const executedSet = new Set(executed.map((test) => test.key));
  const missing = intended.filter((key) => expected(key) && !executedSet.has(key));
  if (missing.length) {
    throw new Error(`The ${role} job did not run ${missing.length} intended test(s): ${missing[0]}.`);
  }

  return {
    schemaVersion: 1,
    role,
    projects: projects ?? [],
    ...(role === 'chrome' ? { shard, shardCount: chromeShardCount } : {}),
    stats: report.stats ?? null,
    intended,
    executed,
  };
}

// Fail closed unless every intended combination ran exactly once across the
// recorded jobs. Records arrive through workflow artifacts and are treated
// as untrusted input: malformed, missing, duplicated, contradictory or
// incomplete records are all failures.
export function evaluateCoverage(records, { requireWebkit = true, allowFull = false } = {}) {
  const errors = [];
  const fail = (message) => errors.push(message);
  if (!Array.isArray(records))
    return { ok: false, errors: [records?.error ?? 'Browser coverage evidence is unreadable.'] };
  if (records.length === 0) return { ok: false, errors: ['No browser coverage evidence was recorded.'] };

  const accepted = [];
  records.forEach((record, index) => {
    const label = `Browser coverage record ${index + 1}`;
    if (!record || typeof record !== 'object' || Array.isArray(record)) return fail(`${label} is not an object.`);
    if (record.schemaVersion !== 1)
      return fail(`${label} has unsupported schema version ${JSON.stringify(record.schemaVersion)}.`);
    // The `full` role is a local Chrome-only run; the aggregate reads hosted
    // artifacts and refuses it unless a local caller asks for it explicitly.
    const roles = allowFull ? ['chrome', 'webkit', 'accessibility', 'full'] : ['chrome', 'webkit', 'accessibility'];
    if (typeof record.role !== 'string' || !roles.includes(record.role)) {
      return fail(`${label} has unknown role ${JSON.stringify(record.role)}.`);
    }
    if (
      !Array.isArray(record.intended) ||
      record.intended.length === 0 ||
      record.intended.some((key) => typeof key !== 'string')
    ) {
      return fail(`${label} has no valid intended test list.`);
    }
    if (!Array.isArray(record.executed)) return fail(`${label} has no executed test list.`);
    const projects = record.projects ?? [];
    if (!Array.isArray(projects) || !projects.every((project) => Object.values(browserProjects).includes(project))) {
      return fail(`${label} names unknown Playwright projects ${JSON.stringify(record.projects)}.`);
    }
    if (record.role === 'chrome') {
      if (!Number.isInteger(record.shard) || record.shard < 1 || record.shard > chromeShardCount) {
        return fail(`${label} claims Chrome shard ${JSON.stringify(record.shard)}, outside 1..${chromeShardCount}.`);
      }
      if (record.shardCount !== chromeShardCount) {
        return fail(
          `${label} was recorded for ${JSON.stringify(record.shardCount)} shards; this checkout requires ${chromeShardCount}.`,
        );
      }
    }
    accepted.push({ label, record });
  });
  if (errors.length) return { ok: false, errors };

  // Jobs whose environment registers different browsers list different
  // projects, so compare each record's Chrome view (identical everywhere:
  // the Chrome project matches every spec regardless of installed engines).
  const chromeView = (record) =>
    JSON.stringify(record.intended.filter((key) => parseKey(key)?.project === browserProjects.chrome));
  const chromeLists = accepted.map(({ label, record }) => {
    const list = chromeView(record);
    if (list === '[]') fail(`${label} lists no Chrome tests.`);
    return list;
  });
  for (const list of chromeLists.slice(1)) {
    if (list !== chromeLists[0])
      fail('The browser jobs disagree about which Chrome tests the checkout intends to run.');
  }

  const byRole = { chrome: new Map(), webkit: [], accessibility: [] };
  for (const { label, record } of accepted) {
    if (record.role === 'chrome') {
      if (byRole.chrome.has(record.shard))
        fail(`Chrome shard ${record.shard} recorded coverage evidence more than once.`);
      byRole.chrome.set(record.shard, { label, record });
    } else if (record.role !== 'full') {
      // A local `full` record has no required role count; it is still counted
      // in the exactly-once pass below.
      byRole[record.role].push({ label, record });
    }
  }
  // A local `full` record covers the whole checkout in one run, so the hosted
  // per-role counts do not apply to it.
  const localFull = allowFull && accepted.some(({ record }) => record.role === 'full');
  if (!localFull) {
    for (let shard = 1; shard <= chromeShardCount; shard += 1) {
      if (!byRole.chrome.has(shard))
        fail(`Chrome shard ${shard} of ${chromeShardCount} recorded no coverage evidence.`);
    }
    if (byRole.webkit.length !== 1)
      fail(`Exactly one WebKit coverage record is required; found ${byRole.webkit.length}.`);
    if (byRole.accessibility.length !== 1) {
      fail(`Exactly one accessibility coverage record is required; found ${byRole.accessibility.length}.`);
    }
  }

  const { chrome, webkit } = browserProjects;
  // Every test any job intends to run must run exactly once, wherever the
  // environment that saw it.
  const intended = new Map();
  for (const { record } of accepted) for (const key of record.intended) intended.set(key, intended.get(key) ?? 0);
  if (![...intended.keys()].some((key) => key.startsWith(`${chrome}|`))) {
    fail('The intended test list contains no Chrome project.');
  }
  if (requireWebkit && ![...intended.keys()].some((key) => key.startsWith(`${webkit}|`))) {
    fail('The intended test list contains no WebKit project, so the required WebKit engine is not covered.');
  }

  for (const { label, record } of accepted) {
    const owned = roleSlice(record.role, { shard: record.shard, projects: record.projects });
    for (const entry of record.executed) {
      const key = typeof entry?.key === 'string' ? entry.key : null;
      if (!key) {
        fail(`${label} has an executed entry without a test key.`);
        continue;
      }
      if (!record.intended.includes(key)) {
        fail(`${label} executed ${key}, which it did not itself intend to run.`);
        continue;
      }
      if (!intended.has(key) || !owned(key)) {
        fail(`${label} executed ${key}, which belongs to another job.`);
        continue;
      }
      if (entry.status !== 'passed' && entry.status !== 'skipped') {
        fail(`${label} reports ${key} as ${JSON.stringify(entry.status)}.`);
      }
      intended.set(key, intended.get(key) + 1);
    }
  }

  // A skip is recorded coverage only when it is not the whole story: a file
  // whose every test was skipped in a project proves nothing, and a required
  // engine with no passing test could be skipped wholesale.
  const attempted = new Map();
  const passed = new Map();
  for (const { record } of accepted) {
    for (const entry of record.executed) {
      const parsed = parseKey(entry.key);
      if (!parsed) continue;
      const group = `${parsed.project}|${parsed.file}`;
      attempted.set(group, (attempted.get(group) ?? 0) + 1);
      if (entry.status === 'passed') passed.set(group, (passed.get(group) ?? 0) + 1);
    }
  }
  for (const group of attempted.keys()) {
    if (!passed.has(group)) fail(`Every test in ${group} was skipped; a skipped suite is not coverage.`);
  }
  for (const project of requireWebkit ? [chrome, webkit] : [chrome]) {
    if (![...passed.keys()].some((group) => group.startsWith(`${project}|`))) {
      fail(`The ${project} project has no passing test, so it may have been skipped wholesale.`);
    }
  }

  const repeated = [...intended].filter(([, count]) => count > 1).map(([key]) => key);
  if (repeated.length) fail(`${repeated.length} intended test(s) ran more than once: ${repeated[0]}.`);
  const neverRan = [...intended].filter(([, count]) => count === 0).map(([key]) => key);
  if (neverRan.length) fail(`${neverRan.length} intended test(s) never ran: ${neverRan[0]}.`);

  return { ok: errors.length === 0, errors };
}

// `actions/download-artifact` with `merge-multiple: false` writes one
// directory per artifact; a flat directory of records is also accepted.
export function loadEvidenceRecords(directory) {
  const files = [];
  for (const entry of readdirSync(directory, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
    const target = path.join(directory, entry.name);
    if (entry.isDirectory()) {
      for (const name of readdirSync(target).sort()) {
        if (name === evidenceFileName) files.push(path.join(target, name));
      }
    } else if (entry.name === evidenceFileName) {
      files.push(target);
    }
  }
  if (!files.length) throw new Error(`No ${evidenceFileName} record found under ${directory}.`);
  // One file may hold several records when one process ran several checks.
  return files.flatMap((file) => {
    const parsed = JSON.parse(readFileSync(file, 'utf8'));
    return (Array.isArray(parsed) ? parsed : [parsed]).map((record) => ({ file, record }));
  });
}

if (process.argv[1] === import.meta.filename) {
  // `--local` verifies evidence recorded by a developer's own run: the
  // documented Chrome-only setup has no WebKit project and records a `full`
  // role, while the hosted aggregate keeps requiring WebKit.
  const local = process.argv.includes('--local');
  const directory = process.argv.slice(2).find((value) => !value.startsWith('--'));
  if (!directory) throw new Error('Expected: node scripts/qa/browser-evidence.mjs [--local] <directory>');
  let outcome;
  try {
    const records = loadEvidenceRecords(directory);
    outcome = evaluateCoverage(
      records.map((entry) => entry.record),
      { requireWebkit: !local, allowFull: local },
    );
    if (outcome.ok) {
      const total = records.reduce((sum, entry) => sum + entry.record.executed.length, 0);
      console.log(
        `Browser coverage complete: ${total} project/test combinations ran exactly once across ${records.length} records.`,
      );
    }
  } catch (error) {
    outcome = { ok: false, errors: [error.message] };
  }
  for (const error of outcome.errors) console.error(`::error::${error}`);
  process.exit(outcome.ok ? 0 : 1);
}
