# Quality ratchets

Each ratchet gate is warn-only and growth-blocking. A gate reports every finding,
but only a finding count above its checked-in baseline fails the build. Change a
gate's `mode` from `"ratchet"` to `"blocking"` in `scripts/qa/ratchets.json` to
make every finding fail without changing any other setting.

## Clippy pedantic

`Cargo.toml` enables `clippy::pedantic` at warn level for every workspace crate.
The ratchet gate runs `cargo clippy --workspace --all-targets --all-features
--locked --message-format=json`, deduplicates diagnostic locations and compares
the warning count with the `clippy-pedantic` baseline.

Existing `#[allow(clippy::too_many_arguments)]` suppressions and the one
`#[allow(clippy::type_complexity)]` suppression are documented exceptions for this
stage; do not add a new `allow` without a comment that justifies it. Removing the
suppressions or lowering the baseline is follow-up work.

## ESLint complexity and size limits

`eslint.config.mjs` sets `complexity`, `max-lines` and `max-params` at ceilings the
current source passes. They are warnings so the legacy lint command can report
them, and the `eslint-limits` ratchet compares the full ESLint finding count with
its baseline. New limit findings fail; lowering a ceiling is allowed only once the
affected file passes at the lower value.

The source `web/js/bridge.js` is linted. The generated `web/public/bridge.js`
bundle is excluded with the rest of `web/public/**`: `npm run bundle` builds it
from the linted source and bundles pinned third-party libraries, so linting it
reports findings in dependency code rather than project code.

## TypeScript

`tsconfig.json` includes every module under `web/js/` with `allowJs` and `checkJs`
plus strict mode. `npm run typecheck` runs the `typecheck` ratchet over the full
project, so existing `error TS` diagnostics are reported and counted but only a
count above the baseline fails. Use `npx tsc --noEmit --pretty false` to inspect the
complete diagnostic list.

## File-size ceilings

`scripts/qa/ratchets.json` records an exact line ceiling for every tracked source
file under `crates/core/src`, `web/src` and `web/js`. The `file-size` ratchet runs
in `qa:quick`, `qa:pre-push` and `qa:full`, so CI blocks any line added above a
ceiling. Existing files start at their current size, so the baseline is zero
violations.

Process for changing a ceiling:

- When splitting or refactoring a module, lower its ceiling in the same change to
  the new line count. Never raise a ceiling.
- When deleting a file, remove its ceiling entry.
- When adding a source file, add its current line count to the ceilings map; the
  ratchet reports unlisted source files.
