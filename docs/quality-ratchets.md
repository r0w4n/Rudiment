# Quality ratchets

Each ratchet gate is warn-only and growth-blocking. A gate reports every finding,
but only a finding count above its checked-in baseline fails the build. Change a
gate's `mode` from `"ratchet"` to `"blocking"` in `scripts/qa/ratchets.json` to
make every finding fail without changing any other setting.

## Clippy pedantic

`Cargo.toml` enables `clippy::pedantic` at warn level for every workspace crate.
The gate first runs Clippy with pedantic warnings suppressed and all remaining
warnings denied, preserving the existing blocking behavior for rustc and default
Clippy lints. It then disables `clippy::all`, enables `clippy::pedantic`, and
deduplicates those diagnostic locations against the `clippy-pedantic` baseline.

Existing `#[allow(clippy::too_many_arguments)]` and `#[allow(clippy::type_complexity)]`
suppressions are accepted for this stage, but they are not yet individually
justified in code. Do not add a new `allow` without a comment that justifies it.
Removing the suppressions or lowering the baseline is follow-up work. Non-pedantic
Clippy and rustc warnings are always blocking, so only pedantic findings count
against the baseline.

## ESLint complexity and size limits

`eslint.config.mjs` sets `complexity`, `max-lines` and `max-params` at ceilings the
current source passes. They are warnings, and the `eslint-limits` ratchet counts
findings for the `complexity`, `max-lines` and `max-params` rules against its
baseline. New limit findings fail; lowering a ceiling is allowed only once the
affected file passes at the lower value. Any other ESLint finding, such as a
`no-unused-vars` error, is always blocking.

The source `web/js/bridge.js` is linted. Only the generated
`web/public/bridge.js` bundle is excluded: `npm run bundle` builds it from the
linted source and bundles pinned third-party libraries, so linting it reports
findings in dependency code rather than project code.

## TypeScript

`tsconfig.json` includes every module under `web/js/` with `allowJs` and `checkJs`
plus strict mode. `npm run typecheck` runs the `typecheck` ratchet over the full
project, so existing `error TS` diagnostics are reported and counted but only a
count above the baseline fails. Diagnostics in TypeScript config files,
config-level diagnostics (`TS5xxx`/`TS6xxx`), and any diagnostic in the strict
files (`highway-controller.mjs`, `presentation-host.mjs`,
`highway-svg.mjs`, `presentation-types.d.mts`) are always blocking. Use
`npx tsc --noEmit --pretty false` to inspect the complete diagnostic list.

Blocking diagnostic details are retained in
`quality-results/logs/ratchet-<gate>-blocking.log`; ratcheted findings are
retained in `quality-results/logs/ratchet-<gate>.log`.

## File-size ceilings

`scripts/qa/ratchets.json` records an exact line ceiling for every tracked source
file under `crates/core/src`, `web/src` and `web/js`, using the file list from
`git ls-files`. The `file-size` ratchet runs in `qa:quick`, `qa:pre-push` and
`qa:full`, so CI blocks any line added above a ceiling. Existing files start at
their current size, so the baseline is zero violations.

Process for changing a ceiling:

- When splitting or refactoring a module, lower its ceiling in the same change to
  the new line count.
- Do not raise a ceiling for your own new lines.
- A ceiling that is higher than the current line count is stale and fails the gate;
  lower it in the same change.
- When a change integrated from main grows a file or adds a source file, update
  the ceiling or add the entry in the same integration change, so the baseline
  matches main.
- When deleting a file, remove its ceiling entry.
- When adding a source file, add its current line count to the ceilings map; the
  ratchet reports unlisted tracked source files and stale entries for files that
  are no longer tracked.
