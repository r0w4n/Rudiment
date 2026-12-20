// Required-check aggregate for the parallel browser and accessibility jobs.
// GitHub's `needs` context is the only cross-job evidence available: a job that
// never ran reports `skipped`, and a job whose steps were skipped still reports
// `success`. The aggregate therefore requires an explicit `executed` marker
// from each suite unless the documented PR scope decision skipped both.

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
  accessibilityResult,
  browserSkip,
  accessibilitySkip,
  browserEvidence,
  accessibilityEvidence,
}) {
  const errors = [];
  required(buildResult, 'Build production assets', errors);
  required(browserResult, 'Browser correctness', errors);
  required(accessibilityResult, 'Accessibility', errors);
  if (errors.length) return { ok: false, skipped: false, errors };

  const skipped = [browserSkip === 'true', accessibilitySkip === 'true'];
  if (skipped.some(Boolean)) {
    if (!skipped.every(Boolean)) {
      return {
        ok: false,
        skipped: false,
        errors: [
          'Browser correctness and accessibility disagreed about whether QA applies; both must run or both must skip.',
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

  ran(browserEvidence, 'Browser correctness', errors);
  ran(accessibilityEvidence, 'Accessibility', errors);
  return { ok: errors.length === 0, skipped: false, errors };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const outcome = evaluateAggregate({
    buildResult: process.env.BUILD_RESULT,
    browserResult: process.env.BROWSER_RESULT,
    accessibilityResult: process.env.ACCESSIBILITY_RESULT,
    browserSkip: process.env.BROWSER_SKIP,
    accessibilitySkip: process.env.ACCESSIBILITY_SKIP,
    browserEvidence: process.env.BROWSER_EVIDENCE,
    accessibilityEvidence: process.env.ACCESSIBILITY_EVIDENCE,
  });
  for (const error of outcome.errors) console.error(`::error::${error}`);
  if (outcome.reason) console.log(outcome.reason);
  process.exit(outcome.ok ? 0 : 1);
}
