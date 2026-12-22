#!/usr/bin/env bash

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
caller="$root/.github/workflows/opencode-ai-task.yml"
# The run title contains a # within its expression and must be a quoted YAML
# scalar, or GitHub truncates it and rejects every invocation before jobs start.
grep -q '^run-name: "\${{ .* }}"$' "$caller"
ai_setup="$root/.github/actions/setup-ai-task/action.yml"
project_setup="$root/.github/actions/setup-rudiment/action.yml"
preview="$root/.github/workflows/ai-pr-preview.yml"

grep -q 'setup: true' "$caller"
# The caller must use the trusted Central reusable workflow at the approved
# protected main branch; never a fork.
grep -Eq 'uses: r0w4n/central-ai-workflow/\.github/workflows/opencode-ai-task\.yml@main$' "$caller"
! grep -q 'toolchain_profile' "$caller"
grep -q 'issue_comment:' "$caller"
grep -q 'types: \[created\]' "$caller"
# All PR comments are routed; Central owns the comment classification.
grep -q "github.event_name == 'issue_comment' && github.event.issue.pull_request" "$caller"
! grep -q "startsWith(github.event.comment.body" "$caller"
grep -q "task_mode:.*revision" "$caller"
grep -q 'pr_number:' "$caller"
grep -q 'comment_id:' "$caller"
grep -q "options: \[implementation, revision, remediation\]" "$caller"
grep -q 'remediation_event:' "$caller"
grep -q 'remediation_max_attempts:' "$caller"
grep -q 'caller_workflow: opencode-ai-task\.yml' "$caller"
grep -Eq 'actions: write' "$caller"
# Failing-check verification goes through the Checks API ('checks: read' is a
# separate GITHUB_TOKEN scope; a called workflow can never elevate).
grep -Eq 'checks: read' "$caller"
grep -q 'automation_pr_author: central-ai-publisher\[bot\]' "$caller"
grep -q 'approved_base_branch: ${{ github.event.repository.default_branch }}' "$caller"
grep -q 'APP_ID: \${{ secrets.APP_ID }}' "$caller"
grep -q 'APP_PRIVATE_KEY: \${{ secrets.APP_PRIVATE_KEY }}' "$caller"

# The CI remediation router only routes events; Central owns remediation
# policy, state, agent execution and publication.
router="$root/.github/workflows/ai-ci-remediation.yml"
grep -q 'workflow_run:' "$router"
for workflow in 'Quality assurance' 'Performance regression checks' 'CodeQL static security analysis' 'Dependency security'; do
  grep -qF -- "- $workflow" "$router"
done
grep -q 'types: \[completed\]' "$router"
grep -qF 'uses: r0w4n/central-ai-workflow/.github/workflows/ci-remediation.yml@main' "$router"
grep -qF 'automation_pr_author: central-ai-publisher[bot]' "$router"
grep -qF 'approved_base: ${{ github.event.repository.default_branch }}' "$router"
grep -qF 'caller_workflow: opencode-ai-task.yml' "$router"
grep -qF "remediation_max_attempts: '3'" "$router"
grep -qF 'group: ai-ci-remediation-' "$router"
# No routing implementation remains in the caller: Central resolves the PR,
# quiesces checks, classifies failures and dispatches.
! grep -Eq 'auth_pr_for_commit|quiesce_checks|commits/\$\{sha\}/pulls|actions/workflows/\$\{AI_TASK_WORKFLOW\}|gh api|jq ' "$router"
# The router never runs PR code, pushes branches, or merges.
! grep -Eq 'git push|gh pr merge|gh pr (review|checkout)' "$router"
# Keep both task callers aligned. The router's separate evaluation job does
# not implement repairs and receives no registration exception, so check the
# exact job block rather than the whole file.
registration="      qa_registration_paths: '[\"scripts/qa/browser.json\",\"scripts/qa/accessibility.json\",\"scripts/qa/unit.json\"]'"
ai_task_job="$(sed -n '/^  ai-task:$/,/^  [a-z][a-z_-]*:$/p' "$caller" | sed '$d')"
grep -Fxq "$registration" <<<"$ai_task_job"
close_green_job="$(sed -n '/^  close_green_episode:$/,/^  [a-z][a-z_-]*:$/p' "$router" | sed '$d')"
grep -Fxq "$registration" <<<"$close_green_job"
# Green episode closure and the review wakeup stay wired to Central.
grep -q 'remediation_event: checks-passed' "$router"
grep -q 'needs.evaluate.outputs.green_pr' "$router"
grep -q 'uses: ./.github/workflows/ai-review-reconciliation.yml' "$router"

grep -q "save-cache: 'false'" "$ai_setup"
grep -q 'uses: \./\.github/actions/setup-rudiment' "$ai_setup"
! grep -Eq 'npm run build|trunk build|cargo build' "$ai_setup"

grep -q 'node-version: 22' "$project_setup"
grep -q 'wasm32-unknown-unknown' "$project_setup"
grep -q 'TRUNK_VERSION: 0.22.1' "$project_setup"
grep -q 'save-if: \${{ inputs.save-cache }}' "$project_setup"
grep -q 'channel = "1.99.1"' "$root/rust-toolchain.toml"

# An App-authenticated revision push emits pull_request/synchronize, which
# reuses the existing project-owned checks and replaces the same preview URL.
grep -q 'types: \[opened, synchronize, reopened, closed\]' "$preview"
# Application build stays in Rudiment; trusted publication/cleanup is Central.
grep -qF 'uses: r0w4n/central-ai-workflow/.github/workflows/pr-preview.yml@main' "$preview"
grep -qF 'preview_base_url: https://r0w4n.github.io/Rudiment-previews' "$preview"
grep -qF 'comment_marker:' "$preview"
grep -qF 'required_globs:' "$preview"
cleanup_job="$(sed -n '/^  cleanup:$/,$p' "$preview")"
grep -qF "github.event.action == 'closed'" <<<"$cleanup_job"
grep -qF 'head.repo.full_name == github.repository' <<<"$cleanup_job"
grep -qF "startsWith(github.event.pull_request.head.ref, 'ai/')" <<<"$cleanup_job"
grep -qF 'trunk build index.html' "$preview"
! grep -q 'APP_PRIVATE_KEY' <<<"$(sed -n '/^  build:$/,/^  publish:$/p' "$preview")"
grep -q 'pull_request:' "$root/.github/workflows/quality.yml"
grep -q 'pull_request:' "$root/.github/workflows/performance.yml"
grep -q 'pull_request:' "$root/.github/workflows/codeql.yml"
# Dependency audits run on completed PR snapshots inside the existing required quality job.
# The standalone security workflow covers scheduled and dependency-change audits.
quality="$root/.github/workflows/quality.yml"
security="$root/.github/workflows/security.yml"
quality_triggers="$(sed -n '/^on:$/,/^permissions:$/p' "$quality")"
code_and_unit="$(sed -n '/^  code-and-unit:$/,/^  browser:$/p' "$quality")"
grep -q '^  pull_request:$' <<<"$quality_triggers"
grep -q '^  workflow_dispatch:$' <<<"$quality_triggers"
grep -q '^  schedule:$' <<<"$quality_triggers"
! grep -Eq '^[[:space:]]+paths(-ignore)?:' <<<"$quality_triggers"
grep -q 'name: Code quality, unit tests, and build' <<<"$code_and_unit"
# The required browser/accessibility context is an aggregate over the two
# parallel suites and the shared build. Pin its wiring: a rewired aggregate
# that kept the name would otherwise pass every automation check.
aggregate="$(sed -n '/^  browser-and-accessibility:$/,$p' "$quality")"
grep -q 'name: Browser correctness and accessibility' <<<"$aggregate"
grep -qF 'needs: [validation-eligibility, build, browser, accessibility]' <<<"$aggregate"
for output in BROWSER_RESULT ACCESSIBILITY_RESULT BROWSER_SKIP ACCESSIBILITY_SKIP BROWSER_EVIDENCE ACCESSIBILITY_EVIDENCE; do
  grep -qF "${output}:" <<<"$aggregate"
done
grep -qF 'run: node scripts/qa/browser-accessibility-aggregate.mjs' <<<"$aggregate"
# Both suites consume the same scope decision, the same build artifact and
# record executed evidence for the aggregate.
for suite in browser accessibility; do
  suite_job="$(sed -n "/^  ${suite}:\$/,/^  [a-z][a-z-]*:\$/p" "$quality" | sed '$d')"
  grep -qF 'id: scope' <<<"$suite_job"
  grep -qF 'node scripts/qa/browser-scope.mjs' <<<"$suite_job"
  grep -qF 'name: rudiment-dist' <<<"$suite_job"
  grep -qF 'result=executed' <<<"$suite_job"
done
grep -q "cargo-audit: 'true'" <<<"$code_and_unit"
grep -q 'run: npm run qa:security$' <<<"$code_and_unit"
grep -q "cron: '17 6 \* \* \*'" "$security"
grep -q 'run: npm run qa:security$' "$security"
grep -q 'run: npm run qa:security$' "$root/.github/workflows/pages.yml"

echo 'PASS: generic AI implementation, revision, remediation routing and feedback use trusted Central orchestration; Rudiment owns setup, checks and preview regeneration'

# Independent review recovery is a trusted default-branch workflow, not a PR
# comment event or an application-code change.
review_router="$root/.github/workflows/adversarial-review.yml"
review_recovery="$root/.github/workflows/ai-review-reconciliation.yml"
ci_remediation="$root/.github/workflows/ai-ci-remediation.yml"
grep -q 'workflow_dispatch:' "$review_router"
grep -qF "github.event.sender.login == 'github-actions[bot]'" "$review_router"
grep -qF 'github.event.inputs.pr_number' "$review_router"
grep -q 'expected_head:' "$review_router"
grep -q 'expected_base:' "$review_router"
grep -q 'reservation_id:' "$review_router"
grep -q 'schedule:' "$review_recovery"
grep -q 'workflow_dispatch:' "$review_recovery"
grep -qF "cron: '7 * * * *'" "$review_recovery"
grep -Eq 'uses: r0w4n/central-ai-workflow/\.github/workflows/reconcile-review\.yml@main$' "$review_recovery"
grep -q 'actions: write' "$review_recovery"
! grep -q 'secrets:' "$review_recovery"
! grep -q 'contents: write' "$review_recovery"
# The recovery caller runs more than one job, so compare the unique values:
# every job and every caller must agree on the same consumer-owned list.
test "$(grep -h 'required_checks:' "$review_router" "$review_recovery" | sed 's/^[[:space:]]*//' | sort -u | wc -l | tr -d ' ')" -eq 1
echo 'PASS: independent reconciliation, trusted dispatch and mandatory checks are configured'

# A single default-branch metadata controller replaces the policy-blocked
# registrar. CI, remediation completion and base pushes recover work without cron.
test ! -e "$root/.github/workflows/ai-review-start.yml"
! grep -q 'pull_request_target:' "$review_router"
! grep -q 'pull_request_target:' "$review_recovery"
grep -q '^  workflow_run:$' "$review_recovery"
grep -qF 'workflows: [Quality assurance, Performance regression checks, CodeQL static security analysis]' "$review_recovery"
grep -q '^  workflow_call:$' "$review_recovery"
green_close="$(sed -n '/^  close_green_episode:$/,/^  reconcile_after_remediation:$/p' "$ci_remediation")"
after_close="$(sed -n '/^  reconcile_after_remediation:$/,$p' "$ci_remediation")"
grep -qF 'needs: evaluate' <<<"$green_close"
grep -qF "if: needs.evaluate.outputs.green_pr != ''" <<<"$green_close"
grep -qF 'remediation_event: checks-passed' <<<"$green_close"
grep -qF 'needs: close_green_episode' <<<"$after_close"
grep -qF 'uses: ./.github/workflows/ai-review-reconciliation.yml' <<<"$after_close"
grep -qF 'types: [completed]' "$review_recovery"
grep -q '^  push:$' "$review_recovery"
grep -qF 'branches: [main]' "$review_recovery"
grep -qF 'types: [opened, synchronize, reopened, ready_for_review]' "$quality"
# Promotion is guarded, not a rerun and never a skipped success.
grep -q 'ready_for_review' <<<"$quality_triggers"
# All Central entry points follow protected main; never independently pin
# discovery or execution to a stale release.
grep -qF 'uses: r0w4n/central-ai-workflow/.github/workflows/bounded-review.yml@main' "$review_router"
grep -qF 'uses: r0w4n/central-ai-workflow/.github/workflows/adversarial-review.yml@main' "$review_router"
test "$(grep -cE 'uses: r0w4n/central-ai-workflow/\.github/workflows/[^ ]+@main$' "$review_router")" -eq 2
! grep -q 'checkout\|download-artifact\|restore.*cache' "$review_recovery"
echo 'PASS: CI, remediation and base events wake one trusted controller, draft promotion does not rerun CI, and review callers follow protected central main'

# AI-policy publication uses the same trusted-event contract. The public
# repository default event policy blocks pull_request_target; no opt-in and no
# candidate-code pull_request or pull_request_review may replace it. CI/review
# wake-ups plus the hourly reconciliation sweep cover PR lifecycle changes.
policy="$root/.github/workflows/ai-policy.yml"
# Neither the blocked event nor any candidate-controlled pull_request* event,
# in any YAML form.
! grep -Eq '^  pull_request(_target|_review|_review_comment)?:' "$policy"
grep -q '^  workflow_run:$' "$policy"
for workflow in 'Quality assurance' 'Performance regression checks' 'CodeQL static security analysis' 'Adversarial AI review routing'; do
  grep -qF -- "- $workflow" "$policy"
done
grep -qF 'types: [requested, completed]' "$policy"
grep -q '^  issue_comment:$' "$policy"
grep -q '^  issues:$' "$policy"
grep -qF 'types: [labeled, unlabeled, closed, reopened]' "$policy"
grep -q '^  push:$' "$policy"
grep -qF 'branches: [main]' "$policy"
grep -q '^  workflow_dispatch:$' "$policy"
grep -qF 'uses: r0w4n/central-ai-workflow/.github/workflows/ai-policy.yml@main' "$policy"
grep -qF 'caller_workflow: ai-policy.yml' "$policy"
# The job is read-only against repository state except for the two scopes
# Central needs to publish status and requeue its own caller.
grep -qF 'permissions: {}' "$policy"
grep -q 'actions: write' "$policy"
grep -q 'statuses: write' "$policy"
! grep -Eq '^      (contents|pull-requests|issues): write' "$policy"
! grep -q 'secrets:' "$policy"
# A manual dispatch runs the revision the dispatcher selects; only the
# default branch is independently trusted.
grep -qF "github.event_name != 'workflow_dispatch'" "$policy"
grep -qF "github.ref == format('refs/heads/{0}', github.event.repository.default_branch)" "$policy"
# The caller stays thin: Central resolves live state and owns publication.
! grep -Eq 'checkout|download-artifact|restore.*cache|git push|gh pr merge' "$policy"
# The reconciliation sweep republishes the same context on the exact head so a
# missed event cannot leave a pull request without AI-policy evidence.
grep -qF 'publish_ai_policy_shadow: true' "$review_recovery"
echo 'PASS: AI-policy publication wakes on trusted events only and delegates publication to Central'

# Standing consumption policy (docs/central-ai-workflow-consumption.md): every
# Central reusable-workflow reference tracks protected main. A SHA pin or a
# mixed set is a deliberate policy change, not an incidental edit, so it must
# update the policy document and this contract together.
central_references="$(grep -rhoE 'r0w4n/central-ai-workflow/[^[:space:]]+' "$root/.github/workflows" | sort -u)"
test -n "$central_references"
if grep -qv '@main$' <<<"$central_references"; then
  echo 'Central references not tracking protected main:' >&2
  grep -v '@main$' <<<"$central_references" >&2
  exit 1
fi
grep -qF 'central-ai/ai-policy' "$root/docs/central-ai-workflow-consumption.md"
echo 'PASS: Central callers track protected main and the AI-policy auto-merge gate is documented'

# GitHub validates a reusable-workflow call before starting any job: every job
# in the called workflow may request at most the permissions granted by the
# calling job. A violation makes the caller a startup failure with no job to
# inspect, which is how the router's nested recovery job broke the sweep.
WORKFLOW_ROOT="$root" node --input-type=module - <<'NODE'
import { readFileSync, readdirSync } from 'node:fs';
import path from 'node:path';

const directory = path.join(process.env.WORKFLOW_ROOT, '.github', 'workflows');
const rank = { none: 0, read: 1, write: 2 };
const indentation = (line) => line.length - line.trimStart().length;
const ignorable = (line) => !line.trim() || /^\s*#/.test(line);
const scalar = (value) => value.trim().replace(/^(['"])(.*)\1$/, '$2');

function permissionValue(value) {
  const parsed = scalar(value);
  if (parsed === '{}') return {};
  if (parsed === 'read-all') return { all: 'read' };
  if (parsed === 'write-all') return { all: 'write' };
  throw new Error(`unsupported permissions value ${JSON.stringify(value)}`);
}

function parsePermissions(lines, index) {
  const parent = indentation(lines[index]);
  const inline = lines[index].slice(lines[index].indexOf(':') + 1).replace(/\s+#.*$/, '').trim();
  if (inline) return { value: permissionValue(inline), next: index + 1 };
  const value = {};
  let next = index + 1;
  for (; next < lines.length; next++) {
    const line = lines[next];
    if (ignorable(line)) continue;
    if (indentation(line) <= parent) break;
    const entry = line.match(/^\s*([A-Za-z-]+):\s*(\S+)(?:\s+#.*)?$/);
    if (!entry) throw new Error(`unsupported permissions entry: ${line}`);
    value[entry[1]] = scalar(entry[2]);
  }
  return { value, next };
}

function parseWorkflow(source) {
  const lines = source.split(/\r?\n/);
  const workflow = { permissions: undefined, jobs: new Map() };
  let index = 0;
  while (index < lines.length) {
    const line = lines[index];
    if (ignorable(line) || indentation(line) !== 0) {
      index++;
      continue;
    }
    if (/^permissions:/.test(line)) {
      ({ value: workflow.permissions, next: index } = parsePermissions(lines, index));
      continue;
    }
    if (/^jobs:\s*(?:#.*)?$/.test(line)) {
      index++;
      while (index < lines.length) {
        const jobLine = lines[index];
        if (ignorable(jobLine)) {
          index++;
          continue;
        }
        if (indentation(jobLine) < 2) break;
        const header = jobLine.match(/^  ([\w-]+):\s*(?:#.*)?$/);
        if (!header) {
          index++;
          continue;
        }
        const job = { permissions: undefined, uses: undefined };
        index++;
        while (index < lines.length) {
          const entry = lines[index];
          if (ignorable(entry)) {
            index++;
            continue;
          }
          if (indentation(entry) <= 2) break;
          if (indentation(entry) === 4 && /^    permissions:/.test(entry)) {
            ({ value: job.permissions, next: index } = parsePermissions(lines, index));
            continue;
          }
          const uses = entry.match(/^    uses:\s*(\S+)(?:\s+#.*)?$/);
          if (uses) job.uses = scalar(uses[1]);
          index++;
        }
        workflow.jobs.set(header[1], job);
      }
      continue;
    }
    index++;
  }
  return workflow;
}

const effective = (workflow, job) => (job.permissions === undefined ? workflow.permissions : job.permissions);
const requested = (value, permission) => value.all ?? value[permission] ?? 'none';

function violations(files) {
  const parsed = new Map([...files].map(([name, source]) => [name, parseWorkflow(source)]));
  const found = [];
  for (const [caller, callerWorkflow] of parsed) {
    for (const [job, entry] of callerWorkflow.jobs) {
      if (!entry.uses?.startsWith('./.github/workflows/')) continue;
      const called = path.posix.normalize(entry.uses.slice(2));
      const calledWorkflow = parsed.get(called);
      if (!calledWorkflow) throw new Error(`${caller}:${job} calls ${called}, which is not a local workflow`);
      const ceiling = effective(callerWorkflow, entry);
      if (!ceiling) throw new Error(`${caller}:${job} declares no permissions`);
      for (const [calledJob, nested] of calledWorkflow.jobs) {
        const request = effective(calledWorkflow, nested);
        if (!request) throw new Error(`${called}:${calledJob} declares no permissions`);
        for (const permission of new Set([...Object.keys(ceiling), ...Object.keys(request)])) {
          const wanted = requested(request, permission);
          const allowed = requested(ceiling, permission);
          if (!Object.hasOwn(rank, wanted) || !Object.hasOwn(rank, allowed)) {
            throw new Error(`unsupported permission level for ${permission}: requested ${wanted}, allowed ${allowed}`);
          }
          if (rank[wanted] > rank[allowed]) found.push({ caller, job, called, calledJob, permission, wanted, allowed });
        }
      }
    }
  }
  return found;
}

const files = new Map(
  readdirSync(directory)
    .filter((name) => /\.ya?ml$/.test(name))
    .map((name) => [`.github/workflows/${name}`, readFileSync(path.join(directory, name), 'utf8')]),
);
const real = violations(files);
if (real.length) throw new Error(`nested reusable-workflow permissions exceed their caller: ${JSON.stringify(real)}`);
if (![...parseWorkflow(files.get('.github/workflows/ai-ci-remediation.yml')).jobs].some(([, job]) => job.uses === './.github/workflows/ai-review-reconciliation.yml')) {
  throw new Error('the remediation-to-reconciliation call was not checked');
}

// Mutation check: restore the reported defect and require rejection.
const caller = '.github/workflows/ai-ci-remediation.yml';
const source = files.get(caller);
const start = source.indexOf('  reconcile_after_remediation:');
if (start < 0) throw new Error('the reconciliation caller is missing');
const patched = source.slice(0, start) + source.slice(start).replace(/^      issues: write$/m, '      issues: read');
if (patched === source) throw new Error('the caller does not grant issues: write; the regression check cannot prove the defect');
files.set(caller, patched);
const regression = violations(files);
if (!regression.some((v) => v.calledJob === 'recover' && v.permission === 'issues' && v.wanted === 'write' && v.allowed === 'read')) {
  throw new Error(`the under-granted caller was not rejected: ${JSON.stringify(regression)}`);
}

// A called workflow's job inherits its workflow-level permissions when it has
// no job-level override; the caller ceiling still applies to that effective set.
// Quoted scalars and a comment on the permissions header are valid YAML.
const inherited = violations(new Map([
  ['.github/workflows/caller.yml', 'permissions: {}\njobs:\n  call:\n    permissions:\n      issues: read\n    uses: ./.github/workflows/called.yml\n'],
  ['.github/workflows/called.yml', 'permissions: # inherited policy\n  issues: "write"\njobs:\n  work:\n    runs-on: ubuntu-latest\n'],
]));
if (!inherited.some((v) => v.calledJob === 'work' && v.permission === 'issues' && v.wanted === 'write' && v.allowed === 'read')) {
  throw new Error(`workflow-level permission inheritance was not validated: ${JSON.stringify(inherited)}`);
}

// Quoted permission levels are valid YAML and must compare like bare scalars.
const quoted = violations(new Map([
  ['.github/workflows/caller.yml', 'permissions: {}\njobs:\n  call:\n    permissions:\n      actions: read\n    uses: ./.github/workflows/called.yml\n'],
  ['.github/workflows/called.yml', 'permissions: {}\njobs:\n  work:\n    permissions:\n      actions: "write"\n    runs-on: ubuntu-latest\n'],
]));
if (!quoted.some((v) => v.permission === 'actions' && v.wanted === 'write' && v.allowed === 'read')) {
  throw new Error(`quoted permission levels were not compared: ${JSON.stringify(quoted)}`);
}

// An inherited Object prototype key is not a permission level.
let rejectedUnknown = false;
try {
  violations(new Map([
    ['.github/workflows/caller.yml', 'permissions: {}\njobs:\n  call:\n    permissions:\n      actions: read\n    uses: ./.github/workflows/called.yml\n'],
    ['.github/workflows/called.yml', 'permissions: {}\njobs:\n  work:\n    permissions:\n      actions: constructor\n    runs-on: ubuntu-latest\n'],
  ]));
} catch {
  rejectedUnknown = true;
}
if (!rejectedUnknown) throw new Error('an inherited object key was accepted as a permission level');
NODE
echo 'PASS: every local reusable-workflow call fits inside its caller permission ceiling'

# Consumers use the shared Central policy rather than interpreting lifecycle markers.
for workflow in quality performance codeql ai-pr-preview; do
  file="$root/.github/workflows/$workflow.yml"
  grep -qF 'uses: r0w4n/central-ai-workflow/.github/workflows/validation-eligibility.yml@main' "$file"
  grep -qF 'automation_pr_author: central-ai-publisher[bot]' "$file"
  # The gate checks out the pinned Central policy read-only, reads exact-head
  # check runs for promotion evidence, and gets nothing else.
  eligibility_job="$(sed -n '/^  validation-eligibility:$/,/^  [a-z][a-z-]*:$/p' "$file" | sed '$d')"
  grep -qF 'contents: read' <<<"$eligibility_job"
  grep -qF 'checks: read' <<<"$eligibility_job"
  ! grep -qE '(^| )(actions|checks|contents|issues|packages|pull-requests|security-events|statuses): write' <<<"$eligibility_job"
  ! grep -qF 'central-ai-implementation-pending' "$file"
done
# Required jobs are fail-closed: a gate error or unproven promotion fails the
# check instead of leaving a skipped job that native protection can accept.
for workflow in quality performance codeql; do
  file="$root/.github/workflows/$workflow.yml"
  grep -qF 'types: [opened, synchronize, reopened, ready_for_review]' "$file"
  grep -qF 'if: always()' "$file"
  grep -qF "needs.validation-eligibility.result != 'success' || needs.validation-eligibility.outputs.run_validation == ''" "$file"
  grep -qF "needs.validation-eligibility.outputs.run_validation == 'blocked'" "$file"
  grep -qF "needs.validation-eligibility.outputs.run_validation == 'true'" "$file"
done
grep -qF "if: needs.build.result == 'success'" "$preview"
echo 'PASS: expensive PR jobs consume shared Central validation eligibility and fail closed'

echo 'PASS: expensive PR jobs consume shared Central validation eligibility'

# Shared delivery configuration has one consumer-owned source. Required checks
# come from a repository variable with a documented fallback, every caller must
# agree, and the approved base is native default-branch metadata.
for workflow in adversarial-review ai-review-reconciliation; do
  grep -qF 'required_checks: ${{ vars.AI_REQUIRED_CHECKS ||' "$root/.github/workflows/$workflow.yml"
done
test "$(grep -h 'required_checks:' "$root"/.github/workflows/adversarial-review.yml "$root"/.github/workflows/ai-review-reconciliation.yml | sort -u | wc -l | tr -d ' ')" -eq 1
! grep -rqE 'approved_base(_branch)?: main$' "$root/.github/workflows"
grep -qF 'approved_base: ${{ github.event.repository.default_branch }}' "$root/.github/workflows/ai-ci-remediation.yml"
grep -qF 'approved_base_branch: ${{ github.event.repository.default_branch }}' "$root/.github/workflows/opencode-ai-task.yml"
# Native event filters cannot use expressions, so `branches: [main]` is a
# documented exception. Pin its exact extent so a new hardcoded default branch
# cannot appear silently. The event-driven AI-policy caller is the sixth: its
# push wake-up republishes policy after a base merge, alongside the
# reconciliation sweep.
test "$(grep -rh 'branches: \[main\]' "$root/.github/workflows"/*.yml | wc -l | tr -d ' ')" -eq 6
# When the repository variable is set, its live value must be a usable list;
# Central's checker compares it with native protection during rollout.
if [ -n "${AI_REQUIRED_CHECKS:-}" ]; then
  jq -e 'type == "array" and length > 0 and (unique | length) == length' <<<"${AI_REQUIRED_CHECKS}" >/dev/null
fi
echo 'PASS: shared delivery configuration is owned once and follows native default-branch metadata'

# Experimental Agentic Workflow definitions are retired from the delivery
# surface (#128); their sources and evidence live in Central.
test -z "$(find "$root/.github/workflows" -maxdepth 1 -name 'gh-aw-*' -print -quit)"
echo 'PASS: experimental Agentic Workflow definitions are retired from the delivery surface'
