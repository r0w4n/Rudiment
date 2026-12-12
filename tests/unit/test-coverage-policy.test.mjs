import assert from 'node:assert/strict';
import { readdirSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  accessibilitySuites,
  browserSuites,
  diagnosticSpecPattern,
  jsUnitTests,
  temporaryBrowserExclusions,
} from '../../scripts/qa/suites.mjs';

const root = fileURLToPath(new URL('../..', import.meta.url));
const e2eDirectory = path.join(root, 'tests', 'e2e');
const unitDirectory = path.join(root, 'tests', 'unit');
const specFiles = readdirSync(e2eDirectory)
  .filter((file) => file.endsWith('.spec.ts'))
  .map((file) => `tests/e2e/${file}`)
  .sort();
const unitFiles = readdirSync(unitDirectory)
  .filter((file) => file.endsWith('.test.mjs'))
  .map((file) => `tests/unit/${file}`)
  .sort();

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
  assert.deepEqual(
    [...jsUnitTests].sort(),
    unitFiles,
    'tests/unit discovery and the qa:unit manifest must match',
  );
});
