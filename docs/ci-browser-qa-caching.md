# Browser QA caching and build-artifact reuse (issue 484)

This document specifies the CI change for
[issue 484](https://github.com/r0w4n/Rudiment/issues/484) and records the
evidence that can be gathered without editing protected CI files. The
workflow and action files are protected from autonomous edits, so this
proposal is the reviewable deliverable; the owner applies the snippets below
and records the after-run numbers.

## Current state

- `.github/actions/setup-rudiment/action.yml` already caches:
  - `~/.npm` (line 43: key hashes `package-lock.json`, `package.json` and
    `.npmrc`);
  - Rust `target/` and `~/.cargo/bin` through `Swatinem/rust-cache`
    (lines 57–65: `shared-key: rudiment`, plus a key containing `trunk`,
    `wasm32-unknown-unknown` and Trunk 0.22.1);
  - the pinned Trunk binary (lines 67–104: the key contains Trunk 0.22.1 and
    the truncated SHA-256 `2ab8d548fd5ed9c` of the verified tarball).
- There is no Playwright browser cache, and hosted CI installs no Playwright
  browser (see “Playwright evidence” below).
- `quality.yml` builds the production assets in **two** independent jobs:
  `code-and-unit` (lines 68–74) and `browser-and-accessibility`
  (`npm run qa:browser` on line 119; the `browser` profile in
  `scripts/qa/run.mjs` lines 63–64 includes the `build` check).
- `dist/` is never handed between jobs. `scripts/qa/build-provenance.mjs`
  already records source/output hashes in `dist/.rudiment-build.json`, and
  `tests/e2e/server-setup.ts` (line 15) verifies them on every browser run.
  With `RUDIMENT_E2E_SKIP_BUILD=1` a stale or missing build fails instead of
  being silently reused (see the local validation below), so cross-job reuse
  is already safe at the script level.

The remaining duplication is the second WASM build plus a cold browser start.

## Measured baseline

Numbers below come from the GitHub Actions API for the baseline run cited in
the issue, [run 50408548765](https://github.com/r0w4n/Rudiment/actions/runs/50408548765)
(PR #482, base `8743c9d7`):

| Job / step                                     | Duration |
| ---------------------------------------------- | -------: |
| Entire workflow run                            |  13m 55s |
| `Code quality, unit tests, and build`          |   5m 51s |
| └ `setup-rudiment`                             |      45s |
| └ `npm run qa:quick`                           |      91s |
| └ `npm run qa:unit`                            |      86s |
| └ Build production assets                      |     111s |
| `Browser correctness and accessibility`        |  13m 38s |
| └ `setup-rudiment`                             |      45s |
| └ `npm run qa:browser` (build + browser tests) |  12m 19s |
| └ `npm run qa:a11y -- --skip-build`            |      17s |

The same production build therefore runs twice, and 111s of the browser job is
the duplicate build. On the current PR head, run
[50412495311](https://github.com/r0w4n/Rudiment/actions/runs/50412495311) still
spent 114s on “Build production assets” in `code-and-unit`; its browser job was
correctly skipped because this PR only changes documentation.

## Cache evidence

The setup action writes cache results to a check-run notice and the job
summary (action.yml lines 126–152). Measured notices:

- Baseline run 50408548765, both the `code-and-unit` and browser jobs:
  `npm-cache=true, rust-cache=true, trunk-cache=true, npm=3s, total=44s`.
- Current PR head run 50412495311, `code-and-unit`:
  `npm-cache=true, rust-cache=true, trunk-cache=true, npm=3s, total=45s`.

These are exact hits (`cache-hit == true`), not `restore-keys` fallbacks, so
the existing npm, Rust and Trunk keys are effective. No key change is needed.
A lockfile, toolchain or Trunk-version change misses the cache because the
relevant value is part of the key; that is the stale-cache guard.

## Playwright evidence

- `playwright.config.ts` lines 49–53 run `desktop-chrome` with
  `channel: 'chrome'`, i.e. the runner’s installed Chrome.
- The WebKit project is registered only when a WebKit build already exists
  (lines 12–29 and 58–66). `TESTING.md` line 91 records that hosted CI
  provides only runner Chrome, so WebKit stays skipped there.
- No workflow or script runs `playwright install`; the only reference is the
  manual instruction in `TESTING.md`. The Quality run’s step list contains no
  browser-install step.

A Playwright browser cache would therefore be a no-op in hosted CI and is not
added. If WebKit coverage is enabled later, add the install **and** the cache
together, keyed by the Playwright version in `package-lock.json`.

## Proposed changes

### 1. Build once and share `dist/`

Add a dedicated build job so the browser job starts as early as possible
instead of waiting for the unit tests. Keep the required check name on
`code-and-unit` and make it depend on the build.

```yaml
build:
  needs: validation-eligibility
  if: always()
  runs-on: ubuntu-24.04
  timeout-minutes: 20
  steps:
    - name: Refuse an undecided eligibility gate
      if: needs.validation-eligibility.result != 'success' || needs.validation-eligibility.outputs.run_validation == ''
      run: |
        echo '::error::The shared validation-eligibility gate did not produce a decision. A skipped required job is not validation.'
        exit 1
    - name: Refuse unproven promotion
      if: needs.validation-eligibility.outputs.run_validation == 'blocked'
      run: |
        echo "::error::${{ needs.validation-eligibility.outputs.reason }}"
        exit 1
    - uses: actions/checkout@v7
      if: needs.validation-eligibility.outputs.run_validation == 'true'
    - uses: ./.github/actions/setup-rudiment
      if: needs.validation-eligibility.outputs.run_validation == 'true'
    - name: Build production assets
      if: needs.validation-eligibility.outputs.run_validation == 'true'
      run: |
        started=$(date +%s)
        npm run build
        duration=$(( $(date +%s) - started ))
        echo "Production compilation: ${duration}s" >>"$GITHUB_STEP_SUMMARY"
    - uses: actions/upload-artifact@v7
      if: needs.validation-eligibility.outputs.run_validation == 'true'
      with:
        name: rudiment-dist
        path: dist
        # dist/.rudiment-build.json is hidden; without it strict reuse fails.
        include-hidden-files: true
        if-no-files-found: error
        retention-days: 1
```

Then:

- `code-and-unit` gets `needs: [validation-eligibility, build]`, drops its
  own build step, and keeps its existing name so the required check does not
  change.
- `browser-and-accessibility` gets `needs: [validation-eligibility, build]`
  and replaces the setup/build sequence (current lines 117–122) with:

```yaml
- uses: actions/checkout@v7
  if: needs.validation-eligibility.outputs.run_validation == 'true'
  with:
    fetch-depth: 0
- name: Determine whether browser QA applies
  id: scope
  # unchanged
- uses: actions/download-artifact@v7
  if: needs.validation-eligibility.outputs.run_validation == 'true' && steps.scope.outputs.skip != 'true'
  with:
    name: rudiment-dist
    path: dist
- uses: ./.github/actions/setup-rudiment
  if: needs.validation-eligibility.outputs.run_validation == 'true' && steps.scope.outputs.skip != 'true'
- run: npm run qa:browser -- --skip-build
  if: needs.validation-eligibility.outputs.run_validation == 'true' && steps.scope.outputs.skip != 'true'
- run: npm run qa:a11y -- --skip-build
  if: needs.validation-eligibility.outputs.run_validation == 'true' && steps.scope.outputs.skip != 'true'
```

`--skip-build` drops only the explicit `build` check (`scripts/qa/run.mjs`
lines 113–114); Playwright’s global setup still verifies
`dist/.rudiment-build.json` strictly. The artifact is produced by the same
commit in the same workflow run, so the source fingerprint is identical. If the
artifact is missing, the browser job fails closed instead of rebuilding
silently.

### 2. Playwright browser cache (only if browsers are installed)

See “Playwright evidence”; nothing to cache today. Add this only together with
an actual browser install (for example WebKit coverage):

```yaml
- name: Restore Playwright browsers
  id: playwright-cache
  uses: actions/cache/restore@v4
  with:
    path: |
      ~/.cache/ms-playwright
      ~/Library/Caches/ms-playwright
    key: ${{ runner.os }}-${{ runner.arch }}-playwright-${{ hashFiles('package-lock.json') }}
    restore-keys: |
      ${{ runner.os }}-${{ runner.arch }}-playwright-
- name: Install Playwright browsers
  if: steps.playwright-cache.outputs.cache-hit != 'true'
  shell: bash
  run: npx playwright install --with-deps webkit
- name: Save Playwright browsers
  if: inputs.save-cache == 'true' && steps.playwright-cache.outputs.cache-hit != 'true'
  uses: actions/cache/save@v4
  with:
    path: |
      ~/.cache/ms-playwright
      ~/Library/Caches/ms-playwright
    key: ${{ runner.os }}-${{ runner.arch }}-playwright-${{ hashFiles('package-lock.json') }}
```

The key is content-addressed by the pinned Playwright version in
`package-lock.json`; a browser upgrade misses instead of restoring a
mismatched build.

## Correctness guardrails

- Never cache `dist/` itself. Only the run-scoped artifact is shared, and it
  carries the provenance marker.
- Keep `RUDIMENT_E2E_SKIP_BUILD=1` for reused builds; `server-setup.ts` must
  continue to fail on a stale or incomplete artifact.
- Keep `include-hidden-files: true`; otherwise the marker is missing and reuse
  correctly fails closed (but the optimisation is lost).
- Do not add a browser cache without a browser install, and do not cache
  credentials, model sessions or test results.
- Caches stay branch-scoped; untrusted PRs cannot populate a cache restored by
  the default branch.

## Local validation of artifact reuse (2026-12-19)

The reuse path was exercised in this checkout without workflow changes:

1. `npm run build` produced `dist/` with the provenance marker (Rust/WASM
   compile 28.3s, whole command ~40s on a warm `target/`).
2. Running `RUDIMENT_E2E_SKIP_BUILD=1 node
scripts/qa/build-provenance.mjs ensure` against that intact artifact (the
   same files a downloaded artifact would contain) printed `Reusing verified
production build (strict skip-build)` and exited 0.
3. Appending to `dist/.rudiment-build.json` (a stale artifact) exited 1 with
   `A fresh production build is required: build inputs or outputs changed`.
4. Deleting the marker (an incomplete artifact) exited 1 with
   `A fresh production build is required: ...`.
5. Restoring the intact artifact exited 0 again.
6. `npm run qa:a11y -- --skip-build` consumed that artifact with no rebuild:
   12/12 accessibility tests passed in 30.5s (`QA PASSED: 1 passed`).

This proves the mechanism works and fails closed at the script level. It is
not a hosted-CI cross-job run; that needs the workflow change applied.

## Acceptance status

| Criterion                                                                  | Status in this run                                                                                                                         |
| -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Rust/target cache effective and keyed correctly (`AC-ee67a31b58bc`)        | Evidence recorded: exact hit `true` on the baseline and current head; key includes toolchain/target/Trunk inputs.                          |
| npm cache effective and keyed correctly (`AC-260f4fcc3de6`)                | Evidence recorded: exact hit `true`; key hashes the lockfile, `package.json` and `.npmrc`.                                                 |
| Playwright browser cache effective and keyed correctly (`AC-2f4e3c354cb8`) | Not applicable today: no browser is installed in CI; the runner Chrome is used. Cache+install snippet supplied for future WebKit coverage. |
| No stale-cache correctness risk (`AC-b3437fa0e1e9`)                        | Keys include lockfile/toolchain/browser version; strict provenance verification was validated to fail closed locally.                      |
| Browser QA reuses the build artifact (`AC-2e59160ed585`)                   | Mechanism validated locally; applying the workflow handoff is blocked because `.github/` is protected in this run.                         |
| Before/after wall-clock timings (`AC-5da7b9235c34`)                        | Before recorded above from run 50408548765; after requires the owner-applied workflow change and a new run.                                |

## Timing plan (after numbers to be recorded on the PR)

| Metric                                 | Before (50408548765) |            After |
| -------------------------------------- | -------------------: | ---------------: |
| `code-and-unit` wall clock             |               5m 51s |          pending |
| `browser-and-accessibility` wall clock |              13m 38s |          pending |
| Production compilation                 |        111s × 2 jobs | once (projected) |
| Environment preparation                |          45s per job |          pending |
| Browser/accessibility test duration    |        12m 19s + 17s |          pending |

Add no `workflow_dispatch` input or environment switch; the cache and artifact
handoff are unconditional.
