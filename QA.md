# Rudiment quality assurance

Rudiment uses one set of repository commands for developers, Codex, Git hooks, and GitHub Actions. The commands call established tools directly and write a structured report to `quality-results/latest.json`, a readable summary to `quality-results/latest.md`, and full output to `quality-results/logs/`.

## Prerequisites

Use Node.js 22, Rust 1.99.1 as pinned by `rust-toolchain.toml`, Chrome, the `wasm32-unknown-unknown` Rust target, Trunk 0.22.1, and locked npm dependencies. Dependency security also requires `cargo-audit`:

```bash
rustup target add wasm32-unknown-unknown
cargo install trunk --version 0.22.1 --locked
cargo install cargo-audit --locked
npm ci
```

## Shared commands

| Command                  | Scope                                                                                                                                                             |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `npm run qa:quick`       | ESLint (including complexity/size limits), adopted Prettier scope, Rust formatting/checking, Clippy (pedantic ratchet), TypeScript ratchet, and file-size ratchet |
| `npm run qa:unit`        | Locked Rust workspace and JavaScript presentation unit tests                                                                                                      |
| `npm run qa:security`    | High/critical npm advisories and RustSec advisories                                                                                                               |
| `npm run qa:a11y`        | Production build plus focused Playwright/axe WCAG automation                                                                                                      |
| `npm run qa:browser`     | Production build plus functional and performance-correctness browser tests                                                                                        |
| `npm run qa:performance` | Production build plus the existing fast real-Chrome measurements and enforced validation                                                                          |
| `npm run qa:full`        | All mandatory local checks, including fast performance validation                                                                                                 |
| `npm run qa:report`      | Reprint the latest consolidated result and preserve its failure exit code                                                                                         |

See `docs/quality-ratchets.md` for the warn-only ratchet gates (Clippy pedantic, ESLint complexity/size limits, TypeScript, and per-file line ceilings), their baselines, and how to flip one to fully blocking.

Each command is unattended and returns non-zero when a mandatory check fails, a required metric is missing, a dependent check is skipped, or a required executable is unavailable. The runner continues independent checks so one invocation yields a useful consolidated report. `--skip-build` may be passed after `--` only when the caller has already produced the current `dist/` in the same job.

Browser and accessibility tests start their own production-build server on an OS-assigned loopback port. Direct Playwright runs reuse a verified production build when the recorded fingerprint still matches, and rebuild from current source otherwise. QA runs reuse a build only when the recorded source fingerprint and built output hashes still match; a build-input edit, an untracked build-input addition, a tracked deletion, or an altered compiled asset fails before the server starts. Test-only files (tests/, documentation, CI configuration, QA tooling) do not participate in the fingerprint, so they never force a rebuild. `npm run build` writes the fingerprint only after a successful Trunk build; the Pages job records it after its Pages-relative build.

### Registering tests

Append the exact repository-relative test path to the appropriate version 1 JSON file. Keep existing entries in order.

| Gate                  | Manifest                        |
| --------------------- | ------------------------------- |
| Browser correctness   | `scripts/qa/browser.json`       |
| Accessibility (axe)   | `scripts/qa/accessibility.json` |
| JavaScript unit tests | `scripts/qa/unit.json`          |

Each file contains only `{"version": 1, "tests": [...]}`. Both Central task callers declare these files in `qa_registration_paths`. This lets Central validate an additive, task-related registration during remediation even when the original PR omitted the manifest. Changes to the runner, diagnostics and exclusions remain outside that exception.

Run `node --test tests/unit/test-coverage-policy.test.mjs` to reconcile the lists with the files in `tests/e2e/` and `tests/unit/`. The loader in `scripts/qa/suites.mjs` keeps temporary exclusions separate. Underscore-prefixed `_*.spec.ts` diagnostics remain excluded by Playwright. See `docs/pr-check-test-audit.md` for the historical audit.

### Browser execution

Playwright runs fully parallel: tests within a single spec file are distributed across the default worker count (half the CPU cores, two workers on four-vCPU CI runners). Do not reintroduce per-file sequential execution, and keep timing-sensitive audio/timing assertions tolerant of modest CPU contention; if a parallelism-induced flake appears, isolate that test rather than disabling workers globally. The QA runner streams each subprocess's output live to the console while still writing the same text to `quality-results/logs/<check>.log`, so long browser runs remain observable in CI and failure diagnostics are preserved.

For a local run that should match a smaller hosted runner, set `RUDIMENT_PLAYWRIGHT_WORKERS` to a positive integer (for example, `RUDIMENT_PLAYWRIGHT_WORKERS=2 npm run qa:pre-push`). This changes concurrency only; the full selected browser and accessibility suites still run, and the default worker count is unchanged.

Hosted browser validation runs the same suites as separate jobs on the shared production artifact: Chrome correctness in `--chrome-shard=<n>` shards, the WebKit engine in its own job (`--project=desktop-webkit`) and accessibility (`--project=desktop-chrome`, repeated on WebKit by the WebKit job). `scripts/qa/browser-shards.mjs` assigns every registered spec to exactly one Chrome shard, balanced by measured duration (`node scripts/qa/browser-shards.mjs` prints the plan; `--weights <playwright-json-report>` refreshes the measured table). Chrome jobs use the runner's Google Chrome and install no browser; only the WebKit job installs WebKit and its host packages, so an operating-system package stall cannot delay Chrome coverage. `node scripts/qa/browser-evidence.mjs --local <directory>` verifies evidence recorded by a developer's own run against the same rules (the documented Chrome-only setup has no WebKit project and records a `full` role), while the hosted aggregate keeps requiring WebKit. Every browser job writes `quality-results/browser-evidence.json` (intended `--list` combinations versus those its Playwright JSON report shows ran), and the required aggregate verifies that the union covers every intended project/test combination exactly once. A missing WebKit project, a shard that recorded nothing, a spec that ran twice or a test that never ran fails the required check instead of silently reducing coverage.

During implementation, select the tests that exercise the changed behavior and run them after meaningful edits. Do not repeatedly run the full Playwright suite or increase timeouts to hide a failure. PR CI remains the comprehensive regression gate. To compare a failure with `main`, use a separate clean worktree, install locked dependencies, build it fresh, then run the same test with the same browser and environment. Record the two results and classify a failure as a regression, reproduced on `main`, or environment-dependent; a stash without rebuilding does not establish a baseline.

The QA runner keeps Playwright failure artifacts in `test-results/browser/` and `test-results/a11y/` respectively, so the accessibility run does not erase browser failure traces in a combined gate. A later run of the same suite replaces its previous artifacts.

Prettier initially covers the QA/configuration surface and new accessibility suite. Existing condensed application and long browser-test sources remain linted but are not mechanically reformatted, avoiding a high-risk, unrelated rewrite of timing-sensitive code. New files should join the formatter scope when practical.

## Hooks

Install the tracked hooks once per repository:

```bash
npm run hooks:install
```

Git shares `core.hooksPath` across all worktrees. The installer therefore always points it at the main worktree's `.githooks` directory, even when you run it from a linked worktree. The hooks keep working in every worktree after a temporary worktree is deleted. The installer reports the configured path, the path from `git rev-parse --git-path hooks`, and checks that `pre-commit` and `pre-push` are executable at the resolved location.

Pre-commit scopes checks to staged file names: Prettier and ESLint run only on relevant staged additions and modifications, plus cargo fmt for staged Rust files. It includes JS, TS, TSX, JSX, CSS, HTML, JSON, Markdown, and YAML selections and never rewrites or stashes unstaged files. Selection is based on the working-tree index and includes deletion records only for scoping decisions; deleted files are not passed to tools.

Pre-push is a fast local pre-filter that runs ESLint, repository formatting, Rust formatting, Rust workspace checks, Rust Clippy, Rust unit/integration tests, JavaScript unit tests, and the production build. It uses fail-fast mode, writes a structured report, caches a successful clean `HEAD^{tree}` plus profile, and holds a per-worktree lock so concurrent QA runs cannot race. Browser tests, accessibility tests, npm audit, cargo audit, and performance checks are CI-only. GitHub Actions on the exact head is the merge gate and repeats the complete required checks independently of the local pre-filter.

## Security model

- `npm audit --audit-level=high` and `cargo audit` provide local and CI software-composition analysis.
- CodeQL scans JavaScript/TypeScript and Rust on pull requests, `main`, and a schedule. Hosted CodeQL availability and the repository's code-scanning entitlement can only be confirmed after the workflow runs.
- MIDI parsing rejects files over 8 MiB, more than 100,000 events, invalid/truncated SMF data, unsupported timing, invalid tempo/meter metadata, and files without playable notes. Deterministic tests exercise these boundaries, including a pathological event-count fixture.
- Expensive coverage-guided fuzzing is not part of routine checks. It remains a future hardening option if parser changes or threat evidence justify the maintenance cost.
- OWASP ZAP is not a mandatory gate. Rudiment is a static, client-side Pages application with no application server/API, and a baseline scan of Python's local static server would mainly report non-production response headers. Browser input tests, dependency review, CodeQL, CSP/hosting review, and MIDI parser boundaries provide more relevant coverage. Reassess ZAP if network-facing application endpoints are introduced.

## Accessibility scope and limits

Playwright and `@axe-core/playwright` scan the main practice workspace, text-equivalent note feedback, library/settings/statistics surfaces, narrow layout, keyboard focus, and 200% browser zoom against applicable WCAG 2.x A/AA rules. Functional browser tests also cover dialog focus trapping/restoration, responsive layouts, keyboard operation, and visible text alternatives for timing judgements.

Automation does not prove WCAG 2.2 AA conformance. Releases still need manual checks for logical reading/focus order, screen-reader announcements during practice, musical notation comprehension, zoom/reflow across supported devices, non-colour comprehension, audio alternatives, target size, and real keyboard/MIDI workflows. The timing legend and per-note accessible labels provide a non-colour alternative for score feedback, but should be included in manual assistive-technology review.

## Performance authority

The fast suite enforces required metrics, sample minima, matching scenario workloads, finite results, and absolute callback/score-update budgets. Relative comparisons require the same platform, architecture, CPU model, browser major version, and workload signature. The checked-in baseline was re-recorded on the Linux/x64 GitHub runner with structured browser metadata and CPU identity, so matching hardware enforces the relative gate; a different CPU model or browser major is reported as diagnostic. GitHub runners still vary in throughput, so read relative failures alongside the absolute budgets. Heap growth and animation-frame observations remain diagnostic because Chromium heap sampling is not controlled GC telemetry and headless frame delivery is noisy.

## GitHub Actions and reports

- `quality.yml`: pull-request and nightly dependency security, code, unit, build, browser, and accessibility gates. The required code-and-unit check includes both npm and RustSec audits, even when lockfiles are unchanged. For PRs, browser and accessibility QA skip only when the full base/head diff contains approved documentation paths, approved workflow or automation-test paths, or a mix of those, and any edit to `quality.yml` is confined to its trigger or validation-eligibility sections. Documentation is an explicit allowlist in `scripts/qa/browser-scope.mjs`: the named repository-level Markdown documents plus Markdown and common image files under `docs/`. Markdown elsewhere (for example fixture READMEs or files under `web/`), non-documentation files under `docs/`, and any browser job, setup, command, application, test, dependency, build configuration, unknown, or ambiguous change run the full suite. Scheduled and manual runs always run it. Each browser and accessibility job summary records the classification reason, including when documentation alone made browser QA inapplicable; code/unit/build, workflow syntax formatting, and automation regression checks still execute on skipped PRs. A skip means the browser and accessibility suites did not run. The production build runs in its own job; the parallel browser and accessibility jobs download that run-scoped artifact. Browser QA verifies its provenance marker and falls back to a full local build when it is missing or stale, so reuse can never skip QA or accept an unverified build; accessibility verifies it strictly because it has no build fallback. A lightweight aggregate job keeps the required Browser correctness and accessibility check name and fails unless every suite succeeds (or the same documented PR scope decision skips them all), and its coverage-evidence check fails closed on a missing, duplicated or incomplete project/test combination. Playwright browser binaries are cached by the locked dependency set (so a Playwright upgrade misses). Only the WebKit job installs WebKit's host libraries; the Chrome shards and the accessibility job use the runner's Google Chrome and install nothing.
- `security.yml`: lockfile-triggered and daily dependency audits, independent of pull-request activity.
- `codeql.yml`: hosted JavaScript/TypeScript and Rust SAST.
- `performance.yml`: pull-request fast gates and scheduled/on-demand full plus endurance profiling.
- `pages.yml`: repeats release gates, builds the Pages-relative asset graph once, and deploys only from its successful build job.

Parallel browser/accessibility timing for issue #486 (hosted `ubuntu-24.04`, Chrome/WebKit, two browser workers): the serial browser+accessibility job measured 732/851/787 s (median 787 s) across runs 50486183002, 50529486216 and 50556126195, with workflow spans of 919/1025/959 s (median 959 s) and a median 1174 s of runner consumption. After the split, runs 50560809121 and 50566734392 measured 759/742 s for `Browser correctness`, 139/169 s for `Accessibility` (suite 64.5/61.8 s, fully overlapped), and 4/5 s for the aggregate, with workflow spans of 939/954 s. The browser suite remains the long pole, so the critical-path saving is about 30-60 s and within browser run-to-run variance; runner consumption rose to 1300/1363 s because the accessibility job repeats environment setup and Playwright provisioning.

Jobs use the local setup action and the same npm entry points as developers. Reports, Playwright failures, performance JSON/Markdown, and traces are retained as workflow artifacts. GitHub's native checks and notifications identify failed jobs; no third-party notification service is required.
