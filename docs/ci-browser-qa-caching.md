# Browser QA caching and build-artifact reuse (issue 484)

This document specifies the CI change for
[issue 484](https://github.com/r0w4n/Rudiment/issues/484). CI workflow and
action files are protected from autonomous edits, so this proposal is the
reviewable deliverable; the owner applies the snippets below.

## Current state

- `.github/actions/setup-rudiment/action.yml` already caches:
  - `~/.npm` (key includes `package-lock.json`, `package.json`, `.npmrc`);
  - Rust `target/` and `~/.cargo/bin` through `Swatinem/rust-cache` with
    `shared-key: rudiment` (key includes `trunk`, the `wasm32` target and
    Trunk 0.22.1);
  - the pinned Trunk binary (version + checksum in the key).
- There is no Playwright browser cache.
- `quality.yml` builds the production assets in **two** independent jobs:
  `code-and-unit` (final step) and `browser-and-accessibility`
  (`npm run qa:browser` runs the `build` check first).
- `dist/` is never handed between jobs. `scripts/qa/build-provenance.mjs`
  already records source/output hashes in `dist/.rudiment-build.json`, and
  `tests/e2e/server-setup.ts` verifies them on every browser run. With
  `RUDIMENT_E2E_SKIP_BUILD=1` a stale or missing build fails instead of being
  silently reused, so cross-job reuse is already safe at the script level.

The remaining duplication is the second WASM build plus a cold browser start.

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
  and replaces the setup/build sequence with:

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

`--skip-build` drops the explicit `build` check; Playwright's global setup
still verifies `dist/.rudiment-build.json` strictly. The artifact is produced
by the same commit in the same workflow run, so the source fingerprint is
identical. If the artifact is missing, the browser job fails closed instead
of rebuilding silently.

### 2. Playwright browser cache (only if browsers are installed)

Hosted CI currently uses `channel: 'chrome'`, i.e. the runner's Chrome, so
there is nothing for Playwright to download and a browser cache would be a
no-op. Add the cache only together with an actual browser install (for
example WebKit coverage):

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
`package-lock.json`; a browser upgrade therefore misses instead of restoring a
mismatched build.

### 3. Rust and npm caches

No key change is needed. `shared-key: rudiment` already lets the build,
unit-test and browser jobs restore each other's Rust artifacts within the same
branch scope; the npm key is already lockfile-based. Verify from the job
summaries that exact hits are reported (`npm cache exact hit`,
`Rust cache exact hit`, `Trunk cache exact hit`) rather than relying on
`restore-keys` fallbacks.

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

## Timing plan (to be recorded on the PR)

No timing is claimed here because the CI change is not applied in this run.
Use run 50408548765 as the before baseline and record, from the workflow run
summary for the after run:

| Metric                                  |         Before |   After |
| --------------------------------------- | -------------: | ------: |
| `code-and-unit` wall clock              |       baseline | measure |
| `browser-and-accessibility` wall clock  |       baseline | measure |
| Production compilation                  | repeated twice |    once |
| Environment preparation (setup summary) |       baseline | measure |
| Browser/accessibility test duration     |       baseline | measure |

Add no `workflow_dispatch` input or environment switch; the cache and artifact
handoff are unconditional.
