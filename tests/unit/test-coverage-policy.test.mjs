import assert from 'node:assert/strict';
import { copyFileSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import {
  accessibilitySuites,
  browserSuites,
  diagnosticSpecPattern,
  jsUnitTests,
  temporaryBrowserExclusions,
} from '../../scripts/qa/suites.mjs';

const root = fileURLToPath(new URL('../..', import.meta.url));

// Recurse so a suite placed in a subdirectory cannot escape reconciliation.
// The patterns mirror the collectors rather than one repository extension:
// Playwright's default `**/*.@(spec|test).?(c|m)[jt]s?(x)` for browser specs
// (underscore diagnostics are classified separately below) and node:test's
// `*.test.{js,cjs,mjs}` unit files.
function discover(directory, prefix, pattern) {
  return readdirSync(directory, { withFileTypes: true })
    .flatMap((entry) => {
      const relative = `${prefix}/${entry.name}`;
      if (entry.isDirectory()) return discover(path.join(directory, entry.name), relative, pattern);
      return pattern.test(entry.name) ? [relative] : [];
    })
    .sort();
}

const specFiles = discover(path.join(root, 'tests', 'e2e'), 'tests/e2e', /\.(spec|test)\.[cm]?[jt]sx?$/);
const unitFiles = discover(path.join(root, 'tests', 'unit'), 'tests/unit', /\.test\.(?:js|cjs|mjs)$/);

test('every collected browser spec is gated, run as accessibility, diagnostic, or explicitly excluded', () => {
  const gated = new Set(browserSuites);
  const accessibility = new Set(accessibilitySuites);
  const excluded = new Set(Object.keys(temporaryBrowserExclusions));
  assert.equal(gated.size, browserSuites.length, 'browser suite list contains duplicates');
  assert.equal(accessibility.size, accessibilitySuites.length, 'accessibility suite list contains duplicates');

  const unaccounted = [];
  for (const file of specFiles) {
    const classifications = [
      gated.has(file),
      accessibility.has(file),
      excluded.has(file),
      diagnosticSpecPattern.test(file),
    ].filter(Boolean).length;
    assert.ok(classifications <= 1, `${file} is classified more than once`);
    if (classifications === 0) unaccounted.push(file);
  }
  assert.deepEqual(unaccounted, [], `browser specs missing from every QA gate: ${unaccounted.join(', ')}`);

  const collected = new Set(specFiles);
  for (const file of [...browserSuites, ...accessibilitySuites, ...excluded]) {
    assert.ok(collected.has(file), `${file} is listed in the QA manifest but is not collected`);
  }
});

test('temporary browser exclusions name an owning issue and a concrete reason', () => {
  for (const [file, exclusion] of Object.entries(temporaryBrowserExclusions)) {
    assert.match(exclusion.issue, /^#\d+(?:\/#\d+)?$/, `${file} must name an owning issue`);
    assert.ok(exclusion.reason.length > 40, `${file} must explain the observed failure`);
  }
});

test('every JavaScript unit test file is executed by qa:unit', () => {
  assert.equal(new Set(jsUnitTests).size, jsUnitTests.length, 'JavaScript unit test list contains duplicates');
  assert.deepEqual([...jsUnitTests].sort(), unitFiles, 'tests/unit discovery and the qa:unit manifest must match');
});

test('an appended registration reaches the browser gate without changing other gates', async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), 'rudiment-registration-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const file of ['suites.mjs', 'accessibility.json', 'unit.json']) {
    copyFileSync(path.join(root, 'scripts/qa', file), path.join(dir, file));
  }
  const loader = pathToFileURL(path.join(dir, 'suites.mjs'));
  const candidate = [...browserSuites, 'tests/e2e/fixture/new-registration.spec.ts'];
  const write = (manifest) => writeFileSync(path.join(dir, 'browser.json'), JSON.stringify(manifest));
  write({ version: 1, tests: candidate });
  const suites = await import(loader);
  assert.deepEqual(suites.browserSuites, candidate);
  assert.deepEqual(suites.accessibilitySuites, accessibilitySuites);
  assert.deepEqual(suites.jsUnitTests, jsUnitTests);

  for (const [index, invalid] of [
    { version: 2, tests: candidate },
    { version: 1, tests: candidate, skip: true },
    { version: 1, tests: [] },
    { version: 1, tests: [...candidate, candidate[0]] },
    { version: 1, tests: [...candidate, '--list'] },
    { version: 1, tests: [...candidate, 'tests/e2e/../outside.spec.ts'] },
    { version: 1, tests: [...candidate, jsUnitTests[0]] },
  ].entries()) {
    write(invalid);
    await assert.rejects(import(loader.href + '?invalid=' + index), /Invalid QA registration in browser.json/);
  }

  // A malformed manifest and an offending entry both report the same named error.
  writeFileSync(path.join(dir, 'browser.json'), '{ "version": 1, "tests": [');
  await assert.rejects(
    import(loader.href + '?invalid=malformed'),
    /Invalid QA registration in browser\.json: unreadable manifest/,
  );
  write({ version: 1, tests: [...candidate, '--list'] });
  await assert.rejects(
    import(loader.href + '?invalid=named'),
    /Invalid QA registration in browser\.json: tests\[\d+\] "--list" is not a valid suite path/,
  );
});
