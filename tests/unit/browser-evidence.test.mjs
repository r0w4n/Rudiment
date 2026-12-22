import assert from 'node:assert/strict';
import { test } from 'node:test';
import { evaluateAggregate } from '../../scripts/qa/browser-accessibility-aggregate.mjs';
import {
  evaluateCoverage,
  executedTests,
  intendedTests,
  parseKey,
  recordEvidence,
  testKey,
} from '../../scripts/qa/browser-evidence.mjs';
import { browserProjects, chromeShardCount, chromeShardSpecs } from '../../scripts/qa/browser-shards.mjs';
import { accessibilitySuites, browserSuites } from '../../scripts/qa/suites.mjs';

const { chrome, webkit } = browserProjects;

// A minimal stand-in for the real checkout. Chrome shards run the registered
// browser suite; the accessibility spec belongs to the accessibility job (it
// is not in scripts/qa/browser.json) and to the WebKit job, which also repeats
// the transport-controls keyboard suite on Safari's engine.
const shardPlan = Array.from({ length: chromeShardCount }, (_, index) => chromeShardSpecs(index + 1));
const shardableSpecs = shardPlan.flat();
const accessibilitySpec = accessibilitySuites[0];
const webkitSpecs = [accessibilitySpec, 'tests/e2e/transport-controls.spec.ts'];

// Playwright reports spec paths relative to `testDir` (tests/e2e).
const relative = (file) => file.replace(/^tests\/e2e\//, '');

function specSuite(file, count) {
  return {
    title: '',
    file: relative(file),
    specs: Array.from({ length: count }, (_, index) => ({
      title: `${file} case ${index + 1}`,
      line: index + 1,
      column: 1,
      tests: [],
    })),
  };
}

// The intended list as `npx playwright test --list` would report it: every
// spec in both projects, matching Playwright's project `testMatch`.
function listReport() {
  const files = [...new Set([...shardableSpecs, accessibilitySpec, ...webkitSpecs])];
  const suites = files.map((file) => {
    const suite = specSuite(file, 2);
    for (const spec of suite.specs) {
      spec.tests.push({ projectName: chrome });
      if (webkitSpecs.includes(file)) spec.tests.push({ projectName: webkit });
    }
    return suite;
  });
  return { suites };
}

// Report builder keyed by exact identity, so each test can state precisely
// which combinations ran.
function reportFor(keys, status = 'passed') {
  const grouped = new Map();
  for (const key of keys) {
    const [project, position, titles] = key.split('|');
    const [file, line, column] = position.split(':');
    const id = `${file}:${line}:${column}:${titles}`;
    if (!grouped.has(id)) grouped.set(id, { file, line, column, titles, projects: [] });
    grouped.get(id).projects.push({ project, status });
  }
  const byFile = new Map();
  for (const entry of grouped.values()) {
    if (!byFile.has(entry.file)) byFile.set(entry.file, []);
    byFile.get(entry.file).push(entry);
  }
  return {
    suites: [...byFile].map(([file, entries]) => ({
      title: '',
      file: relative(file),
      specs: entries.map((entry) => ({
        title: entry.titles.split(' › ').at(-1),
        line: Number(entry.line),
        column: Number(entry.column),
        // The shape Playwright writes: a per-test outcome plus attempt results.
        tests: entry.projects.map(({ project, status: projectStatus }) => ({
          projectName: project,
          status: { passed: 'expected', skipped: 'skipped', failed: 'unexpected' }[projectStatus] ?? 'unexpected',
          results: [{ status: projectStatus }],
        })),
      })),
    })),
  };
}

const list = listReport();
const intended = intendedTests(list);
const keysFor = (predicate) => intended.filter((key) => predicate(key, parseKey(key)));

function shardRecord(shard) {
  const specs = shardPlan[shard - 1];
  const keys = keysFor((key, parsed) => parsed.project === chrome && specs.includes(parsed.file));
  return recordEvidence({ role: 'chrome', shard, projects: [chrome], listReport: list, report: reportFor(keys) });
}

function webkitRecord() {
  const keys = keysFor((key, parsed) => parsed.project === webkit);
  return recordEvidence({ role: 'webkit', projects: [webkit], listReport: list, report: reportFor(keys) });
}

function accessibilityRecord(project = chrome) {
  const keys = keysFor((key, parsed) => parsed.project === project && accessibilitySuites.includes(parsed.file));
  return recordEvidence({ role: 'accessibility', projects: [project], listReport: list, report: reportFor(keys) });
}

const completeRecords = () => [
  ...Array.from({ length: chromeShardCount }, (_, index) => shardRecord(index + 1)),
  webkitRecord(),
  accessibilityRecord(),
];

const passingAggregate = {
  buildResult: 'success',
  browserResult: 'success',
  webkitResult: 'success',
  accessibilityResult: 'success',
  browserSkip: '',
  webkitSkip: '',
  accessibilitySkip: '',
  browserEvidence: 'executed',
  webkitEvidence: 'executed',
  accessibilityEvidence: 'executed',
  coverageRecords: completeRecords(),
};

test('a complete run passes and covers every intended combination exactly once', () => {
  const records = completeRecords();
  assert.deepEqual(evaluateCoverage(records), { ok: true, errors: [] });
  const covered = records.flatMap((record) => record.executed.map((entry) => entry.key));
  assert.equal(covered.length, intended.length);
  assert.deepEqual([...covered].sort(), [...intended].sort());
  assert.deepEqual(evaluateAggregate(passingAggregate), { ok: true, skipped: false, errors: [] });
});

test('each Chrome shard only runs its planned specs', () => {
  assert.deepEqual(shardPlan.flat().sort(), [...browserSuites].sort());
  for (const [index, specs] of shardPlan.entries()) {
    const record = shardRecord(index + 1);
    for (const entry of record.executed) {
      const file = `tests/e2e/${entry.key.split('|')[1].split(':')[0]}`;
      assert.ok(specs.includes(file), `${file} is not in shard ${index + 1}`);
    }
  }
});

test('a missing shard record fails coverage', () => {
  const records = completeRecords().filter((record) => !(record.role === 'chrome' && record.shard === 1));
  const outcome = evaluateCoverage(records);
  assert.equal(outcome.ok, false);
  assert.match(
    outcome.errors.join('\n'),
    new RegExp(`Chrome shard 1 of ${chromeShardCount} recorded no coverage evidence`),
  );
});

test('a duplicate shard record fails coverage', () => {
  const outcome = evaluateCoverage([...completeRecords(), shardRecord(1)]);
  assert.equal(outcome.ok, false);
  assert.match(outcome.errors.join('\n'), /Chrome shard 1 recorded coverage evidence more than once/);
});

test('a spec that ran in two shards is a duplicate, not a pass', () => {
  const records = completeRecords();
  const first = records.find((record) => record.role === 'chrome' && record.shard === 1);
  const second = records.find((record) => record.role === 'chrome' && record.shard === 2);
  second.executed.push(first.executed[0]);
  const outcome = evaluateCoverage(records);
  assert.equal(outcome.ok, false);
  assert.match(outcome.errors.join('\n'), /belongs to another job/);
});

test('a skipped test is recorded once while a failed one fails the aggregate', () => {
  for (const status of ['skipped', 'failed', 'timedOut', 'interrupted']) {
    const records = completeRecords();
    records[0].executed[0].status = status;
    const outcome = evaluateCoverage(records);
    if (status === 'skipped') {
      assert.equal(outcome.ok, true, 'an explicitly skipped test is still recorded once');
    } else {
      assert.equal(outcome.ok, false, status);
      assert.match(outcome.errors.join('\n'), new RegExp(status));
    }
  }
});

test('a test that never ran fails coverage', () => {
  const records = completeRecords();
  records.at(-1).executed.pop();
  const outcome = evaluateCoverage(records);
  assert.equal(outcome.ok, false);
  assert.match(outcome.errors.join('\n'), /intended test\(s\) never ran/);
});

test('records that disagree about the intended list fail coverage', () => {
  const records = completeRecords();
  // Every job agrees on the Chrome view; a Chrome job that lists fewer Chrome
  // tests than its peers is a contradiction, not a smaller run.
  records[1].intended = records[1].intended.filter((key) => !key.startsWith(`${chrome}|`)).slice(1);
  const outcome = evaluateCoverage(records);
  assert.equal(outcome.ok, false);
  assert.match(outcome.errors.join('\n'), /disagree about which Chrome tests/);
});

test('an unknown or malformed record fails coverage', () => {
  for (const record of [
    { ...completeRecords()[0], schemaVersion: 2 },
    { ...completeRecords()[0], role: 'matrix' },
    { ...completeRecords()[0], intended: [] },
    { ...completeRecords()[0], executed: null },
    'not a record',
  ]) {
    const outcome = evaluateCoverage([record, ...completeRecords().slice(1)]);
    assert.equal(outcome.ok, false, JSON.stringify(record).slice(0, 80));
  }
});

test('a Chrome record for an unknown shard fails coverage', () => {
  for (const shard of [0, chromeShardCount + 1, 1.5]) {
    const outcome = evaluateCoverage([...completeRecords(), { ...shardRecord(1), shard }]);
    assert.equal(outcome.ok, false, String(shard));
  }
});

test('the WebKit project missing from the intended list fails closed', () => {
  const listWithoutWebkit = {
    suites: list.suites.map((suite) => ({
      ...suite,
      specs: suite.specs.map((spec) => ({
        ...spec,
        tests: spec.tests.filter((entry) => entry.projectName !== webkit),
      })),
    })),
  };
  const withoutWebkit = intendedTests(listWithoutWebkit);
  assert.equal(
    withoutWebkit.some((key) => key.startsWith(`${webkit}|`)),
    false,
  );
  // A WebKit job in a checkout that registers no WebKit project records
  // nothing and must fail instead of passing with silently missing coverage.
  assert.throws(
    () => recordEvidence({ role: 'webkit', projects: [webkit], listReport: listWithoutWebkit, report: { suites: [] } }),
    /No WebKit project is registered/,
  );
  // The same absence is refused again by the aggregate, even if every job
  // produced a self-consistent record for the reduced checkout.
  const reduced = [
    ...Array.from({ length: chromeShardCount }, (_, index) => ({
      ...shardRecord(index + 1),
      intended: withoutWebkit,
    })),
    { schemaVersion: 1, role: 'webkit', intended: withoutWebkit, executed: [] },
    { ...accessibilityRecord(), intended: withoutWebkit },
  ];
  const outcome = evaluateCoverage(reduced);
  assert.equal(outcome.ok, false);
  assert.match(outcome.errors.join('\n'), /contains no WebKit project/);
});

test('a record that claims another role\u2019s tests fails coverage', () => {
  const records = completeRecords();
  const webkitKeys = records.find((record) => record.role === 'webkit').executed.map((entry) => entry.key);
  // The accessibility job runs --project=desktop-chrome; a WebKit entry there
  // belongs to the WebKit job even though the spec file is shared.
  records.find((record) => record.role === 'accessibility').executed.push({ key: webkitKeys[0], status: 'passed' });
  const outcome = evaluateCoverage(records);
  assert.equal(outcome.ok, false);
  assert.match(outcome.errors.join('\n'), /belongs to another job/);
});

test('a shard record that ran a test outside its shard is rejected when recorded', () => {
  const otherShardKey = intended.find((key, index, all) => {
    const parsed = parseKey(key);
    void all;
    return parsed.project === chrome && !shardPlan[0].includes(parsed.file);
  });
  assert.throws(
    () =>
      recordEvidence({
        role: 'chrome',
        shard: 1,
        projects: [chrome],
        listReport: list,
        report: reportFor([otherShardKey]),
      }),
    /outside its slice/,
  );
});

test('a job that skipped part of its slice is rejected when recorded', () => {
  const keys = intended.filter((key) => key.startsWith(`${webkit}|`)).slice(1);
  assert.throws(
    () => recordEvidence({ role: 'webkit', projects: [webkit], listReport: list, report: reportFor(keys) }),
    /did not run 1 intended test/,
  );
});

test('the documented scope skip passes only when every suite skips together', () => {
  const skipped = {
    ...passingAggregate,
    browserSkip: 'true',
    webkitSkip: 'true',
    accessibilitySkip: 'true',
    browserEvidence: '',
    webkitEvidence: '',
    accessibilityEvidence: '',
    coverageRecords: [],
  };
  assert.deepEqual(evaluateAggregate(skipped), {
    ok: true,
    skipped: true,
    errors: [],
    reason: 'Browser and accessibility QA skipped together by the PR scope decision; no suites apply to this change.',
  });
  for (const key of ['browserSkip', 'webkitSkip', 'accessibilitySkip']) {
    const outcome = evaluateAggregate({ ...skipped, [key]: '' });
    assert.equal(outcome.ok, false, key);
  }
});

test('a failed, cancelled or skipped child job is never a pass', () => {
  for (const result of ['failure', 'cancelled', 'skipped', '']) {
    for (const key of ['buildResult', 'browserResult', 'webkitResult', 'accessibilityResult']) {
      const outcome = evaluateAggregate({ ...passingAggregate, [key]: result });
      assert.equal(outcome.ok, false, `${key}=${result}`);
    }
  }
});

test('a successful job without executed evidence is rejected', () => {
  for (const key of ['browserEvidence', 'webkitEvidence', 'accessibilityEvidence']) {
    const outcome = evaluateAggregate({ ...passingAggregate, [key]: '' });
    assert.equal(outcome.ok, false, key);
  }
});

test('an incomplete artifact cannot produce a false green aggregate', () => {
  const outcome = evaluateAggregate({ ...passingAggregate, coverageRecords: completeRecords().slice(1) });
  assert.equal(outcome.ok, false);
  assert.equal(evaluateAggregate({ ...passingAggregate, coverageRecords: [] }).ok, false);
});

test('a failed build is rejected even when every suite claims the scope skip', () => {
  const outcome = evaluateAggregate({
    ...passingAggregate,
    buildResult: 'failure',
    browserSkip: 'true',
    webkitSkip: 'true',
    accessibilitySkip: 'true',
  });
  assert.equal(outcome.ok, false);
});

test('test identities are stable and distinguish projects', () => {
  const identity = { file: 'tests/e2e/a.spec.ts', line: 3, column: 1, titles: ['suite', 'case'] };
  assert.equal(testKey({ ...identity, project: chrome }), testKey({ ...identity, project: chrome }));
  assert.notEqual(testKey({ ...identity, project: chrome }), testKey({ ...identity, project: webkit }));
  assert.equal(executedTests({ suites: [] }).length, 0);
});

test('a file whose every test was skipped is not coverage', () => {
  const records = completeRecords();
  const record = records.find((entry) => entry.role === 'webkit');
  record.executed = record.executed.map((entry) => ({ ...entry, status: 'skipped' }));
  const outcome = evaluateCoverage(records);
  assert.equal(outcome.ok, false);
  assert.match(outcome.errors.join('\n'), /Every test in desktop-webkit\|.* was skipped/);
  assert.match(outcome.errors.join('\n'), /has no passing test/);
});

test('a record cannot claim tests it did not itself intend to run', () => {
  const records = completeRecords();
  const webkitRecord = records.find((record) => record.role === 'webkit');
  const foreign = webkitRecord.executed[0].key;
  webkitRecord.intended = webkitRecord.intended.filter((key) => key !== foreign);
  const outcome = evaluateCoverage(records);
  assert.equal(outcome.ok, false);
  assert.match(outcome.errors.join('\n'), /which it did not itself intend to run/);
});

test('evidence records are loaded from nested or flat artifact directories only', async (t) => {
  const { mkdtempSync, mkdirSync, writeFileSync, rmSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const path = (await import('node:path')).default;
  const { loadEvidenceRecords } = await import('../../scripts/qa/browser-evidence.mjs');
  const root = mkdtempSync(path.join(tmpdir(), 'rudiment-evidence-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const record = { schemaVersion: 1 };
  mkdirSync(path.join(root, 'qa-browser-evidence-shard-1'));
  writeFileSync(path.join(root, 'qa-browser-evidence-shard-1', 'browser-evidence.json'), JSON.stringify(record));
  writeFileSync(path.join(root, 'browser-evidence.json'), JSON.stringify(record));
  writeFileSync(path.join(root, 'qa-browser-evidence-shard-1', 'other.json'), '{}');
  assert.equal(loadEvidenceRecords(root).length, 2);
  // One file from a multi-check process holds an array of records.
  writeFileSync(path.join(root, 'browser-evidence.json'), JSON.stringify([record, record, record]));
  assert.equal(loadEvidenceRecords(root).length, 4);
  assert.throws(
    () => loadEvidenceRecords(mkdtempSync(path.join(tmpdir(), 'rudiment-empty-'))),
    /No browser-evidence.json record found/,
  );
  writeFileSync(path.join(root, 'browser-evidence.json'), '{not json');
  assert.throws(() => loadEvidenceRecords(root), /JSON/);
});

test('a local full-suite record is accepted only by the local verification path', () => {
  const localList = {
    suites: list.suites.map((suite) => ({
      ...suite,
      specs: suite.specs.map((spec) => ({
        ...spec,
        tests: spec.tests.filter((entry) => entry.projectName === chrome),
      })),
    })),
  };
  const keys = intendedTests(localList);
  const record = recordEvidence({ role: 'full', listReport: localList, report: reportFor(keys) });
  assert.equal(evaluateCoverage([record]).ok, false, 'the hosted aggregate refuses a local role');
  assert.deepEqual(evaluateCoverage([record], { requireWebkit: false, allowFull: true }), {
    ok: true,
    errors: [],
  });
});
