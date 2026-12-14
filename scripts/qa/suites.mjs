import { readFileSync } from 'node:fs';

// Central validates append-only registration against Git objects. Validate the
// data here too, before passing any file names to Playwright or node --test.
function loadSuite(file, pattern) {
  const manifest = JSON.parse(readFileSync(new URL(file, import.meta.url), 'utf8'));
  if (
    manifest?.version !== 1 ||
    Object.keys(manifest).length !== 2 ||
    !Array.isArray(manifest.tests) ||
    !manifest.tests.length ||
    new Set(manifest.tests).size !== manifest.tests.length ||
    !manifest.tests.every((entry) => typeof entry === 'string' && pattern.test(entry))
  ) {
    throw new Error('Invalid QA registration in ' + file);
  }
  return manifest.tests;
}

const browserSpec = /^tests\/e2e\/(?:[\w-][\w.-]*\/)*[\w-][\w.-]*\.(spec|test)\.[cm]?[jt]sx?$/;
const unitTest = /^tests\/unit\/(?:[\w-][\w.-]*\/)*[\w-][\w.-]*\.test\.(js|cjs|mjs)$/;

export const browserSuites = loadSuite('browser.json', browserSpec);
export const accessibilitySuites = loadSuite('accessibility.json', browserSpec);
export const jsUnitTests = loadSuite('unit.json', unitTest);

// Underscore-prefixed specs are diagnostic reproductions, excluded from
// default collection by `playwright.config.ts` (`testIgnore`).
export const diagnosticSpecPattern = /\/_[^/]*\.spec\.ts$/;

// Temporary exclusions must name the owning issue and the observed failure.
// Remove an entry only when its owning issue restores the regression coverage.
export const temporaryBrowserExclusions = {};
