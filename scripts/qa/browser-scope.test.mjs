import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { decideBrowserQa, protectedQualityWorkflow } from './browser-scope.mjs';

const quality = readFileSync(new URL('../../.github/workflows/quality.yml', import.meta.url), 'utf8');
const orchestration = quality.replace("    - cron: '41 2 * * *'", "    - cron: '42 2 * * *'");
const eligibility = quality.replace(
  'automation_pr_author: central-ai-publisher[bot]',
  'automation_pr_author: central-ai-publisher-staging[bot]',
);
const browserStep = quality.replace('npm run qa:browser', 'npm run qa:full');
const browserRunner = quality.replace('    timeout-minutes: 35', '    timeout-minutes: 40');
const browserEnv = quality.replace(
  'HEAD_SHA: ${{ github.event.pull_request.head.sha }}',
  'HEAD_SHA: ${{ github.sha }}',
);
const browserSetup = quality.replace(
  "      - uses: ./.github/actions/setup-rudiment\n        if: needs.validation-eligibility.outputs.run_validation == 'true' && steps.scope.outputs.skip != 'true'",
  "      - uses: actions/setup-node@v4\n        if: needs.validation-eligibility.outputs.run_validation == 'true' && steps.scope.outputs.skip != 'true'",
);
const qualityPath = '.github/workflows/quality.yml';
const documentation = 'docs/ai-pr-previews.md';

function classify(paths, headWorkflow = orchestration, more = {}) {
  return decideBrowserQa({
    eventName: 'pull_request',
    paths,
    baseWorkflow: quality,
    headWorkflow,
    ...more,
  });
}

test('trigger and eligibility-only edits skip browser QA', () => {
  assert.equal(classify([qualityPath]).skip, true);
  assert.equal(classify([qualityPath], eligibility).skip, true);
  assert.equal(classify([qualityPath, '.github/workflows/ai-branch-sync.yml']).skip, true);
  assert.equal(classify(['scripts/test-ai-task-environment.sh']).skip, true);
});

test('browser steps, runner, setup and ambiguous workflow edits run full QA', () => {
  for (const changed of [browserStep, browserRunner, browserEnv, browserSetup, quality.replace('jobs:', 'other:')]) {
    assert.equal(classify([qualityPath], changed).skip, false);
  }
  assert.equal(protectedQualityWorkflow(quality.replace('on:', 'when:')), null);
});

test('mixed, unknown, renamed and failed classifications run full QA', () => {
  assert.equal(classify([qualityPath, 'web/src/main.rs']).skip, false);
  assert.equal(classify(['.github/workflows/old.yml', 'web/src/main.rs']).skip, false);
  assert.equal(classify(['.github/workflows/nested/new.yml']).skip, false);
  assert.equal(classify(['.github/actions/setup-rudiment/action.yml']).skip, false);
  assert.equal(classify([qualityPath], orchestration, { diffFailed: true }).skip, false);
  assert.equal(classify([documentation], orchestration, { diffFailed: true }).skip, false);
  assert.equal(classify([]).skip, false);
});

test('approved documentation-only changes skip browser QA with an explicit reason', () => {
  for (const path of [
    documentation,
    'docs/adaptive-cycle.md',
    'docs/screenshots/desktop-practice-view.png',
    'docs/screenshots/exercise-library.svg',
    'README.md',
    'QA.md',
    'AGENTS.md',
  ]) {
    const decision = classify([path]);
    assert.equal(decision.skip, true, path);
    assert.match(decision.reason, /approved documentation paths/);
  }
});

test('documentation mixed with application, test or unknown paths runs full QA', () => {
  for (const path of [
    'web/src/main.rs',
    'web/js/bridge.js',
    // Rust test-only edits are still test code: a docs + focused-test PR (the
    // case behind issue #483) must keep the full browser suite.
    'crates/core/src/scoring.rs',
    'tests/e2e/rudiment.spec.ts',
    'package-lock.json',
    'playwright.config.ts',
    'scripts/qa/suites.mjs',
    'scripts/qa/browser.json',
    'scripts/qa/accessibility.json',
    'scripts/qa/unit.json',
    'unknown/file.txt',
  ]) {
    assert.equal(classify([documentation, path]).skip, false, path);
  }
});

test('documentation combined exclusively with approved workflow changes skips browser QA', () => {
  assert.equal(classify([documentation, '.github/workflows/ai-branch-sync.yml']).skip, true);
  assert.equal(classify([documentation, qualityPath]).skip, true);
  assert.equal(classify([documentation, 'scripts/test-ai-task-environment.sh']).skip, true);
  assert.equal(classify([documentation, qualityPath], browserStep).skip, false);
});

test('documentation-like but unapproved paths run full QA', () => {
  for (const path of [
    'web/public/audio/ATTRIBUTION.md',
    'tests/fixtures/rudiment-reference/README.md',
    'docs/browser-scope.mjs',
    'docs/config.json',
    'notes.md',
  ]) {
    assert.equal(classify([path]).skip, false, path);
  }
});

test('scheduled and manual runs always execute full browser QA', () => {
  for (const eventName of ['schedule', 'workflow_dispatch']) {
    for (const paths of [[qualityPath], [documentation], [documentation, qualityPath]]) {
      assert.equal(
        decideBrowserQa({ eventName, paths, baseWorkflow: quality, headWorkflow: orchestration }).skip,
        false,
      );
    }
  }
});

test('CLI compares the whole PR and treats renames as old and new paths', () => {
  const root = mkdtempSync(join(tmpdir(), 'rudiment-browser-scope-'));
  const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8' }).trim();
  const workflow = join(root, qualityPath);
  const app = join(root, 'web/src/main.rs');
  const output = join(root, 'output');
  const summary = join(root, 'summary');
  const execute = (base, head) => {
    writeFileSync(output, '');
    writeFileSync(summary, '');
    execFileSync(process.execPath, [new URL('./browser-scope.mjs', import.meta.url).pathname], {
      cwd: root,
      env: {
        ...process.env,
        GITHUB_EVENT_NAME: 'pull_request',
        BASE_SHA: base,
        HEAD_SHA: head,
        GITHUB_OUTPUT: output,
        GITHUB_STEP_SUMMARY: summary,
      },
    });
    return { output: readFileSync(output, 'utf8'), summary: readFileSync(summary, 'utf8') };
  };

  try {
    git('init');
    git('config', 'user.name', 'Test');
    git('config', 'user.email', 'test@example.invalid');
    mkdirSync(join(root, '.github/workflows'), { recursive: true });
    mkdirSync(join(root, 'web/src'), { recursive: true });
    mkdirSync(join(root, 'docs/screenshots'), { recursive: true });
    writeFileSync(workflow, quality);
    writeFileSync(app, 'app');
    writeFileSync(join(root, documentation), '# AI PR previews\n');
    writeFileSync(join(root, 'docs/screenshots/example.png'), 'png');
    git('add', '.');
    git('commit', '-m', 'base');
    const base = git('rev-parse', 'HEAD');

    writeFileSync(workflow, orchestration);
    git('add', '.');
    git('commit', '-m', 'orchestration');
    const eligible = git('rev-parse', 'HEAD');
    assert.match(execute(base, eligible).output, /skip=true/);

    writeFileSync(join(root, documentation), '# AI PR previews\n\nUpdated.\n');
    git('add', '--', 'docs');
    git('commit', '-m', 'documentation');
    const documented = git('rev-parse', 'HEAD');
    const docsResult = execute(base, documented);
    assert.match(docsResult.output, /skip=true/);
    assert.match(docsResult.summary, /approved documentation/);

    // A PR containing nothing but documentation also skips when the base
    // already includes the workflow orchestration change.
    const pureDocs = execute(eligible, documented);
    assert.match(pureDocs.output, /skip=true/);
    assert.match(pureDocs.summary, /approved documentation/);

    rmSync(join(root, documentation));
    git('add', '-A', '--', 'docs');
    git('commit', '-m', 'remove documentation');
    const removed = git('rev-parse', 'HEAD');
    const removedResult = execute(eligible, removed);
    assert.match(removedResult.output, /skip=true/);
    assert.match(removedResult.summary, /approved documentation/);

    renameSync(app, join(root, 'docs/renamed-app.md'));
    git('add', '-A', '--', '.github/workflows', 'web/src/main.rs', 'docs');
    git('commit', '-m', 'move application file into documentation');
    const mixed = git('rev-parse', 'HEAD');
    const result = execute(base, mixed);
    assert.equal(result.output, '');
    assert.match(result.summary, /web\/src\/main\.rs/);

    const failed = execute('', '');
    assert.equal(failed.output, '');
    assert.match(failed.summary, /could not be classified/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
