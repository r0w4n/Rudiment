# Native issue-to-CI pilot

This note is for the native issue-to-CI pilot in #252. It documents how to
verify the publishing identity and whether the pilot's checks start without
manual approval. It does not change the existing `ai-task` route.

## Pilot baseline

The first pilot was PR #254. It published as `github-actions[bot]` and its CI
required manual approval. That outcome is the comparison baseline, not
evidence that later pilots publish with an App-backed identity or start CI
automatically. The pilot's maximum patch size was 32 KB, not bytes.

## Verify the publishing identity

Before relying on a native issue run:

1. Open the created PR and check the PR author. The first-pilot identity was
   `github-actions[bot]`; an App-backed publisher should show the intended
   publishing GitHub App identity instead.
2. Inspect the head commit that the run publishes and confirm its author and
   committer match the intended publisher.
3. Record the head SHA. CI results, reviews, and later reruns must be tied to
   that exact SHA before any head is treated as verified.

## Verify unattended check startup

Observe the PR checks after publication. Quality assurance, the fast
performance regression suite, and CodeQL should appear as `pull_request` runs
for the recorded head without an approval or held-for-review prompt. Treat
this as verified only when it is independently observed for that PR; do not
infer it from configuration or from another pilot.

If any check waits for approval, record the publishing identity, the head SHA,
and the check or action that was held. A held run may indicate that publication
used the `github-actions[bot]` baseline rather than the App-backed publishing
path.

Do not approve, merge, or manually start held checks while the pilot identity
is being evaluated.
