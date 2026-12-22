// Required-check aggregate for the parallel browser validation jobs: the
// Chrome shards, the WebKit engine job and the accessibility job.
// GitHub's `needs` context is the only cross-job evidence available: a job
// that never ran reports `skipped`, and a job whose steps were skipped still
// reports `success`. The aggregate therefore requires an explicit `executed`
// marker from every suite unless the documented PR scope decision skipped
// them all, and, when validation ran, verifies the recorded coverage so the
// required check cannot pass while a test ran twice, never ran, or ran on a
// missing browser engine.

import { evaluateCoverage, loadEvidenceRecords } from './browser-evidence.mjs';
import { fileURLToPath } from 'node:url';

const executed = 'executed';

function required(result, name, errors) {
  if (result !== 'success') errors.push(`${name} did not succeed (result: ${result || 'missing'}).`);
}

function ran(evidence, name, errors) {
  if (evidence !== executed) {
    errors.push(`${name} did not record executed test evidence (evidence: ${evidence || 'missing'}).`);
  }
}

export function evaluateAggregate({
  buildResult,
  browserResult,
  webkitResult,
  accessibilityResult,
  browserSkip,
  webkitSkip,
  accessibilitySkip,
  browserEvidence,
  webkitEvidence,
  accessibilityEvidence,
  coverageRecords,
}) {
  const errors = [];
  required(buildResult, 'Build production assets', errors);
  required(browserResult, 'Browser correctness (Chrome shards)', errors);
  required(webkitResult, 'Browser correctness (WebKit)', errors);
  required(accessibilityResult, 'Accessibility', errors);
  if (errors.length) return { ok: false, skipped: false, errors };

  const skipped = [browserSkip === 'true', webkitSkip === 'true', accessibilitySkip === 'true'];
  if (skipped.some(Boolean)) {
    if (!skipped.every(Boolean)) {
      return {
        ok: false,
        skipped: false,
        errors: [
          'Browser and accessibility QA disagree about whether QA applies; every suite must run or all must skip.',
        ],
      };
    }
    return {
      ok: true,
      skipped: true,
      errors: [],
      reason: 'Browser and accessibility QA skipped together by the PR scope decision; no suites apply to this change.',
    };
  }

  ran(browserEvidence, 'Browser correctness (Chrome shards)', errors);
  ran(webkitEvidence, 'Browser correctness (WebKit)', errors);
  ran(accessibilityEvidence, 'Accessibility', errors);
  if (errors.length) return { ok: false, skipped: false, errors };

  const coverage = evaluateCoverage(coverageRecords);
  errors.push(...coverage.errors);
  return { ok: errors.length === 0, skipped: false, errors };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const directory = process.argv[2];
  let coverageRecords;
  try {
    coverageRecords = loadEvidenceRecords(directory).map((entry) => entry.record);
  } catch (error) {
    // A missing or unreadable artifact directory must fail the check.
    coverageRecords = { error: error.message };
  }
  const outcome = evaluateAggregate({
    buildResult: process.env.BUILD_RESULT,
    browserResult: process.env.BROWSER_RESULT,
    webkitResult: process.env.WEBKIT_RESULT,
    accessibilityResult: process.env.ACCESSIBILITY_RESULT,
    browserSkip: process.env.BROWSER_SKIP,
    webkitSkip: process.env.WEBKIT_SKIP,
    accessibilitySkip: process.env.ACCESSIBILITY_SKIP,
    browserEvidence: process.env.BROWSER_EVIDENCE,
    webkitEvidence: process.env.WEBKIT_EVIDENCE,
    accessibilityEvidence: process.env.ACCESSIBILITY_EVIDENCE,
    coverageRecords,
  });
  for (const error of outcome.errors) console.error(`::error::${error}`);
  if (outcome.reason) console.log(outcome.reason);
  process.exit(outcome.ok ? 0 : 1);
}
