# Central AI workflow consumption policy

This document records Rudiment's standing decision for consuming the reusable
workflows in `r0w4n/central-ai-workflow` and the gate that must exist before
native auto-merge is armed. It is a policy decision, not an emergency
response to a particular Central change.

## Decision: track protected `main`

Every Rudiment caller references a Central reusable workflow at `@main`:

```yaml
uses: r0w4n/central-ai-workflow/.github/workflows/<workflow>.yml@main
```

`scripts/test-ai-task-environment.sh` enforces this: a caller pinned to a SHA
or a mixed set of references fails the automation contract test. Pinning is
therefore a deliberate policy change that must update this document and the
test together, never a drive-by edit.

### Rationale

- Central owns the reusable workflow behaviour (authorisation, review,
  remediation, publication) while Rudiment keeps only thin event routers and
  consumer-owned configuration. A local pin duplicates Central's release
  management and lets Rudiment run stale discovery or execution logic.
- The Stage 6 native auto-merge cutover (2026-12-17) already reached Rudiment
  through `@main`. Pinning after the event would not have prevented it and
  would not protect against the next change.
- Tracking protected `main` means reviewed Central changes are the intended
  delivery path; unreviewed changes cannot reach `main` in Central either.

## Canary and adoption procedure

Tracking `@main` is not the same as adopting every new capability blindly.
Before Rudiment relies on a new Central behaviour:

1. **Read the Central change.** Review the merged Central workflow diff or
   release notes and identify the Rudiment callers and permissions it affects.
2. **Exercise it in a non-committing mode first.** Use a manual dispatch with
   `dry_run` enabled (for example the OpenCode AI task caller) or the
   reconciliation/review recovery `workflow_dispatch` on a known pull request.
   Confirm the caller starts, resolves the expected head and base, and reports
   the expected decision without writing.
3. **Keep consumer policy local.** Required checks, approved base and
   registration paths stay in Rudiment's caller configuration; a Central
   change must not silently relocate them.
4. **Observe the next real pull request.** Confirm the AI delivery workflows
   (task, policy publication, review, reconciliation, remediation) behave on
   an actual head before enabling a new write capability such as native
   auto-merge.
5. **On breakage, stop and coordinate.** Disable the affected consumer
   behaviour, report the failure to Central, and prefer a Central fix. A
   temporary SHA pin is allowed only as an explicit incident action: record
   it in this document, update the automation test in the same change, and
   open a follow-up to return to `@main`. Never leave an undocumented pin
   behind.

## `central-ai/ai-policy` before native auto-merge

Rudiment publishes the `central-ai/ai-policy` status on pull request heads:

- `.github/workflows/ai-policy.yml` publishes it event-driven from trusted
  events only (never candidate-controlled `pull_request*` events).
- `.github/workflows/ai-review-reconciliation.yml` passes
  `publish_ai_policy_shadow: true`, which republishes the same context on the
  exact head and recovers missed events on its hourly sweep.

Publishing alone does not gate a merge. Before native auto-merge is armed in
this repository, the `main` ruleset must **require** the `central-ai/ai-policy`
status check with its expected source restricted to **GitHub Actions**:

1. Settings > Rules > Rulesets > the `main` ruleset.
2. Require status checks to pass, and add `central-ai/ai-policy`.
3. Set the expected source for that status to `GitHub Actions` so a
   candidate-run copy cannot satisfy it.
4. Save, then verify on a live pull request that the status appears on the
   head and that a missing or failing status blocks the merge.

This is an owner repository-setting step; it cannot be expressed in workflow
YAML, and the checkout cannot read the live ruleset. Until the ruleset requires
the source-restricted context, native auto-merge must stay unarmed. Central's
guarded review merge remains governed by its own required-check list and does
not bypass branch protection.
