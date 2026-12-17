import { execFileSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const qualityWorkflow = '.github/workflows/quality.yml';

// Conservative documentation allowlist. Only these exact repository-level
// documents and documentation file types under docs/ are known not to affect
// application behaviour. Markdown elsewhere (for example fixture READMEs or
// files under web/) and non-documentation files under docs/ keep full QA.
const rootDocumentation = new Set([
  'AGENTS.md',
  'DEPENDENCY_DECISIONS.md',
  'NOTATION-FEEDBACK-PROGRESS.md',
  'PERFORMANCE.md',
  'PERFORMANCE_REPORT.md',
  'QA.md',
  'README.md',
  'RUDIMENT_STYLE_GUIDE.md',
  'TESTING.md',
  'THIRD_PARTY_NOTICES.md',
]);
const documentationFileType = /\.(md|png|jpe?g|gif|svg|webp)$/i;

function isApprovedDocumentation(path) {
  if (rootDocumentation.has(path)) return true;
  return path.startsWith('docs/') && documentationFileType.test(path);
}

// Only these two YAML sections may differ without changing the browser QA
// contract. Anything we cannot locate unambiguously keeps the full suite.
export function protectedQualityWorkflow(source) {
  const lines = source.split('\n');
  const triggers = lines.flatMap((line, index) => (line === 'on:' ? [index] : []));
  const jobs = lines.flatMap((line, index) => (line === 'jobs:' ? [index] : []));
  const eligibility = lines.flatMap((line, index) => (line === '  validation-eligibility:' ? [index] : []));
  if (triggers.length !== 1 || jobs.length !== 1 || eligibility.length !== 1) return null;
  if (triggers[0] >= jobs[0] || eligibility[0] <= jobs[0]) return null;

  const triggerEnd = lines.findIndex((line, index) => index > triggers[0] && /^\S/.test(line));
  const eligibilityEnd = lines.findIndex(
    (line, index) => index > eligibility[0] && (/^  [\w-]+:/.test(line) || /^\S/.test(line)),
  );
  if (triggerEnd < 0 || triggerEnd > jobs[0] || eligibilityEnd < 0) return null;

  return lines
    .filter(
      (_, index) => (index < triggers[0] || index >= triggerEnd) && (index < eligibility[0] || index >= eligibilityEnd),
    )
    .join('\n');
}

export function decideBrowserQa({ eventName, paths, baseWorkflow, headWorkflow, diffFailed = false }) {
  if (eventName !== 'pull_request') {
    return { skip: false, reason: 'Scheduled and manual runs always execute browser and accessibility QA.' };
  }
  if (diffFailed || !paths?.length) {
    return { skip: false, reason: 'PR changes could not be classified; running full browser QA.' };
  }

  let documentation = false;
  let workflowOrAutomation = false;
  for (const path of paths) {
    if (isApprovedDocumentation(path)) {
      documentation = true;
      continue;
    }
    if (path === qualityWorkflow) {
      workflowOrAutomation = true;
      if (baseWorkflow == null || headWorkflow == null) {
        return { skip: false, reason: 'The quality workflow could not be compared; running full browser QA.' };
      }
      const baseContract = protectedQualityWorkflow(baseWorkflow);
      const headContract = protectedQualityWorkflow(headWorkflow);
      if (baseContract == null || headContract == null || baseContract !== headContract) {
        return {
          skip: false,
          reason: 'The quality workflow browser QA contract changed or is ambiguous; running full browser QA.',
        };
      }
    } else if (/^\.github\/workflows\/[^/]+\.ya?ml$/.test(path) || path === 'scripts/test-ai-task-environment.sh') {
      workflowOrAutomation = true;
    } else {
      return { skip: false, reason: `Browser-relevant or unknown path: ${path}; running full browser QA.` };
    }
  }

  const scope =
    documentation && workflowOrAutomation
      ? 'approved documentation and workflow/automation paths'
      : documentation
        ? 'approved documentation paths'
        : 'approved workflow/automation paths and quality.yml orchestration';
  return {
    skip: true,
    reason: `Browser and accessibility QA skipped: the entire PR changes only ${scope}. Code, unit, build, workflow syntax, and automation checks still run.`,
  };
}

function git(...args) {
  return execFileSync('git', args, { encoding: 'utf8' });
}

function run() {
  const eventName = process.env.GITHUB_EVENT_NAME;
  let decision;
  try {
    const base = process.env.BASE_SHA;
    const head = process.env.HEAD_SHA;
    if (!/^[0-9a-f]{40,64}$/.test(base ?? '') || !/^[0-9a-f]{40,64}$/.test(head ?? '')) {
      throw new Error('Missing or invalid PR commits');
    }
    // Three-dot compares the whole PR; --no-renames exposes both sides of a
    // rename so moving an application file cannot appear workflow-only.
    const paths = git('diff', '--no-renames', '--name-only', '-z', `${base}...${head}`).split('\0').filter(Boolean);
    const qualityChanged = paths.includes(qualityWorkflow);
    decision = decideBrowserQa({
      eventName,
      paths,
      baseWorkflow: qualityChanged ? git('show', `${base}:${qualityWorkflow}`) : undefined,
      headWorkflow: qualityChanged ? git('show', `${head}:${qualityWorkflow}`) : undefined,
    });
  } catch (error) {
    console.warn(`Could not classify PR changes: ${error.message}`);
    decision = decideBrowserQa({ eventName, diffFailed: true });
  }

  console.log(decision.reason);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${decision.reason}\n`);
  if (decision.skip && process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, 'skip=true\n');
}

if (process.argv[1] === fileURLToPath(import.meta.url)) run();
