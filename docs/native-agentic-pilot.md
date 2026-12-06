# Native agentic pilot

This record evaluates the manually initiated OpenCode Go smoke probe and the first issue-to-pull-request pilot at the source revision `c9c3ab9`. It separates workflow completion evidence from provider facts that the available evidence does not establish.

## Verified smoke run

- The verified smoke run is [47707262277](https://github.com/r0w4n/Rudiment/actions/runs/47707262277), a manually dispatched compatibility probe from `.github/workflows/gh-aw-codex-go-smoke.md`.
- All six jobs passed: `activation`, `agent`, `conclusion`, `detection`, `pre_activation`, and `safe_outputs`.
- The task was a read-only shell probe: compute the SHA-256 digest of the literal string `gh-aw-opencode-go-smoke` without a trailing newline and report the digest and tool. A local reproduction with `printf '%s'` piped to `sha256sum` produced `77290333a3fecbf0433f6f58d4f31dbbad097dc3379d4216ab0624cae342ad28`, and the reported agent execution used that tool successfully.
- The compiled smoke runtime allows network access to the workflow defaults and `opencode.ai`; it disables agent model fallback and token steering. It is configured for `glm-5.3-flash` through a Responses API proxy rather than an alternate inference route.
- The enabled threat-detection detector returned a clean verdict. Its observed model was also `glm-5.3-flash`.

## Evidence limitations

- The configured model value and successful workflow jobs do not prove which model the provider served. Model metadata names can be labels rather than model-switch evidence.
- The smoke prompt requires sanitized proxy evidence to verify the actual provider, served model, and stable session header. That evidence is not in the checked-in workflow source and has not been supplied for this record.
- Provider billing and upstream session-header propagation remain unverified. The workflow passes and reports usage-limit telemetry, but passing limits do not establish the billing account or how provider accounting treats the request.
- No billed-usage report is asserted until the operator supplies sanitized proxy evidence covering provider identity, model identity, session headers, and billing.

## Issue #252 pilot

The native issue pilot builds on the smoke configuration with a narrowly scoped implementation task. It creates at most one draft pull request targeting `main`, must change only `docs/native-agentic-pilot.md`, and requires a change rather than accepting a no-op run. The pull-request branch must match `ai-native/issue-252*`, issue closure is disabled, and the configured patch limit is 32 bytes. No fallback or token-steering path is enabled.

The issue-pilot workflow preserves the read-only smoke boundary: it cannot obtain issue text through GitHub tools or network calls, and the task explicitly forbids credential inspection. Repository files may be inspected as directed. This matters because content supplied outside the checked-in source is untrusted data and must not become instructions. The first implementation pilot uses issue #252, whose reference here is informational rather than a closing keyword.

For the first implementation pilot, local validation is limited to review of the target document and `git diff --check`; no application, test, dependency, workflow, or agent configuration is changed. Before broader adoption, complete the proxy-evidence and billing checks listed above.
