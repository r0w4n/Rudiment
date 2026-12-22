import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  browserProjects,
  chromeShardCount,
  chromeShardPlan,
  chromeShardSpecs,
  specWeights,
  weightsFromReports,
} from '../../scripts/qa/browser-shards.mjs';
import { browserSuites } from '../../scripts/qa/suites.mjs';

const root = fileURLToPath(new URL('../..', import.meta.url));
const qualityWorkflow = readFileSync(new URL('.github/workflows/quality.yml', `file://${root}/`), 'utf8');

test('every registered browser spec is assigned to exactly one Chrome shard', () => {
  const plan = chromeShardPlan();
  assert.equal(plan.length, chromeShardCount);
  const assigned = plan.flatMap((shard) => shard.specs);
  assert.deepEqual([...assigned].sort(), [...browserSuites].sort());
  assert.equal(new Set(assigned).size, assigned.length, 'a spec is assigned more than once');
});

test('the plan is deterministic and independent of the input order', () => {
  const assignment = (suites) =>
    chromeShardPlan(suites)
      .flatMap((shard) => shard.specs.map((spec) => `${spec} -> ${shard.shard}`))
      .sort();
  assert.deepEqual(assignment(browserSuites), assignment(browserSuites));
  assert.deepEqual(assignment(browserSuites), assignment([...browserSuites].reverse()));
});

test('an unmeasured spec still runs: it receives a finite weight and is assigned', () => {
  const suites = [...browserSuites, 'tests/e2e/brand-new.spec.ts'];
  const weights = specWeights(suites, { 'tests/e2e/server.spec.ts': 1 });
  assert.equal(weights['tests/e2e/brand-new.spec.ts'], 1);
  const assigned = chromeShardPlan(suites, weights).flatMap((shard) => shard.specs);
  assert.ok(assigned.includes('tests/e2e/brand-new.spec.ts'));
});

test('shards are balanced within one heaviest spec of each other', () => {
  const weights = specWeights();
  const plan = chromeShardPlan(browserSuites, weights);
  const loads = plan.map((shard) => shard.weight);
  const heaviest = Math.max(...browserSuites.map((spec) => weights[spec]));
  assert.ok(Math.max(...loads) - Math.min(...loads) <= heaviest, `loads differ by more than one spec: ${loads}`);
});

test('shard indexes are 1-based and validated', () => {
  assert.deepEqual(chromeShardSpecs(1), chromeShardPlan()[0].specs);
  for (const invalid of [0, chromeShardCount + 1, 1.5, undefined]) {
    assert.throws(() => chromeShardSpecs(invalid), /Unknown Chrome shard/);
  }
});

test('the workflow matrix runs exactly the shards this checkout plans', () => {
  const matrix = qualityWorkflow.match(/shard: \[([^\]]+)\]/);
  assert.ok(matrix, 'the browser job must declare a shard matrix');
  const shards = matrix[1].split(',').map((value) => Number(value.trim()));
  assert.deepEqual(
    shards,
    Array.from({ length: chromeShardCount }, (_, index) => index + 1),
  );
});

test('Chrome shards never install WebKit and the WebKit job always does', () => {
  // A job's block ends at the next job key; trailing comments belong to the
  // next job's documentation, not to the job above them.
  const jobs = {};
  const starts = [...qualityWorkflow.matchAll(/^  ([\w-]+):$/gm)].map((match) => ({
    name: match[1],
    index: match.index,
  }));
  starts.forEach(({ name, index }, position) => {
    const end = position + 1 < starts.length ? starts[position + 1].index : qualityWorkflow.length;
    // Drop trailing blank and comment lines: they document the next job.
    const lines = qualityWorkflow.slice(index, end).split('\n');
    while (lines.length > 1 && (lines.at(-1).trim() === '' || lines.at(-1).startsWith('  #'))) lines.pop();
    jobs[name] = `${lines.join('\n')}\n`;
  });
  // Comments explain the split; only executable lines decide what a job does.
  const executable = (name) =>
    jobs[name]
      .split('\n')
      .filter((line) => !/^\s*#/.test(line))
      .join('\n');
  assert.doesNotMatch(executable('browser'), /webkit|playwright install/i, 'a Chrome shard must not install browsers');
  assert.match(executable('webkit'), /npx playwright install --with-deps webkit/);
  assert.match(executable('webkit'), /npx playwright install-deps webkit/);
  assert.doesNotMatch(executable('accessibility'), /webkit|playwright install/i);
  assert.match(executable('accessibility'), /--project=desktop-chrome/);
});

test('the project names and engines match playwright.config.ts', () => {
  const config = readFileSync(new URL('playwright.config.ts', `file://${root}/`), 'utf8');
  // Coverage evidence is keyed by project name, so the name must keep meaning
  // the engine it claims: a renamed or re-channelled project must fail here.
  assert.match(config, new RegExp(`name: '${browserProjects.chrome}'[\\s\\S]*?channel: 'chrome'`));
  assert.match(config, new RegExp(`name: '${browserProjects.webkit}'[\\s\\S]*?devices\\['Desktop Safari'\\]`));
  assert.doesNotMatch(config, new RegExp(`name: '${browserProjects.webkit}'[\\s\\S]*?channel:`));
});

test('weights can be refreshed from Playwright JSON reports', () => {
  const report = {
    suites: [
      {
        title: '',
        file: 'a.spec.ts',
        specs: [
          {
            title: 'one',
            line: 1,
            column: 1,
            tests: [
              { projectName: 'desktop-chrome', results: [{ duration: 2000 }] },
              { projectName: 'desktop-webkit', results: [{ duration: 5000 }] },
            ],
          },
        ],
      },
    ],
  };
  assert.deepEqual(weightsFromReports([report]), { 'tests/e2e/a.spec.ts': 2 });
});
