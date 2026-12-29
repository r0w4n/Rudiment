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
