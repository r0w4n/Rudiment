import { readFileSync } from 'node:fs';

// Central validates append-only registration against Git objects. Validate the
// data here too, before passing any file names to Playwright or node --test.
function loadSuite(file, pattern) {
  const fail = (detail) => {
    throw new Error(`Invalid QA registration in ${file}: ${detail}`);
  };

  let manifest;
  try {
    manifest = JSON.parse(readFileSync(new URL(file, import.meta.url), 'utf8'));
  } catch (error) {
    fail(`unreadable manifest (${error.message})`);
  }

  if (manifest?.version !== 1) {
    fail(`expected version 1, got ${JSON.stringify(manifest?.version)}`);
  }
  const keys = Object.keys(manifest);
  if (keys.length !== 2 || !keys.includes('tests')) {
    fail(`expected exactly "version" and "tests", got ${JSON.stringify(keys)}`);
  }
  if (!Array.isArray(manifest.tests) || !manifest.tests.length) {
    fail('"tests" must be a non-empty array');
  }
  const registered = new Set();
  for (const [index, entry] of manifest.tests.entries()) {
    if (registered.has(entry)) {
      fail(`tests[${index}] ${JSON.stringify(entry)} is a duplicate`);
    }
    if (typeof entry !== 'string' || !pattern.test(entry)) {
      fail(`tests[${index}] ${JSON.stringify(entry)} is not a valid suite path`);
    }
    registered.add(entry);
  }
  return manifest.tests;
}

const browserSpec = /^tests\/e2e\/(?:[\w-][\w.-]*\/)*[\w-][\w.-]*\.(spec|test)\.[cm]?[jt]sx?$/;
const unitTest = /^(?:tests\/unit\/(?:[\w-][\w.-]*\/)*[\w-][\w.-]*\.test\.(js|cjs|mjs)|web\/tests\/[\w-][\w.-]*\.rs)$/;

export const browserSuites = loadSuite('browser.json', browserSpec);
export const accessibilitySuites = loadSuite('accessibility.json', browserSpec);
export const jsUnitTests = loadSuite('unit.json', unitTest).filter((entry) => !entry.endsWith('.rs'));

// Underscore-prefixed specs are diagnostic reproductions, excluded from
// default collection by `playwright.config.ts` (`testIgnore`).
export const diagnosticSpecPattern = /\/_[^/]*\.spec\.ts$/;

// Temporary exclusions must name the owning issue and the observed failure.
// Remove an entry only when its owning issue restores the regression coverage.
export const temporaryBrowserExclusions = {
  'tests/e2e/adaptive-repeated-timing.spec.ts': {
    issue: '#848',
    reason:
      'Spec drives the retired Coach session mode and adaptive guidance surfaces; replacement quiet-observer and timing-cue coverage lives in coach-delivery-848.spec.ts and timing-key.spec.ts.',
  },
};
