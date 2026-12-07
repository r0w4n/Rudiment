---
name: Native Agentic Workflows issue pilot
on:
  issues:
    types: [labeled]
    names: [ai-native]
  roles: [admin]
if: github.event_name == 'issues' && github.actor == 'r0w4n' && github.event.issue.number == 255 && github.event.issue.state == 'open' && !contains(github.event.issue.labels.*.name, 'ai-task')
permissions:
  contents: read
  issues: read
tools:
  github: false
safe-outputs:
  github-app:
    client-id: ${{ secrets.APP_ID }}
    private-key: ${{ secrets.APP_PRIVATE_KEY }}
    owner: r0w4n
    repositories: [Rudiment]
    ignore-if-missing: false
  report-issues: false
  threat-detection:
    report-as-issue: false
    continue-on-error: false
  create-pull-request:
    draft: true
    max: 1
    title-prefix: "[ai-native] "
    base-branch: main
    allowed-branches: ["ai-native/issue-255*"]
    stacked: false
    fallback-as-issue: false
    auto-close-issue: false
    if-no-changes: error
    protected-files: blocked
    allowed-files: ["docs/native-agentic-ci.md"]
    max-patch-files: 1
    max-patch-size: 32
  noop:
    report-as-issue: false
  report-missing-tool:
    create-issue: false
  report-missing-data:
    create-issue: false
  report-incomplete:
    create-issue: false
  report-failure-as-issue: false
  report-failed-jobs: false
observability:
  otlp: false
engine:
  id: codex
  model: glm-5.3-flash
  model-provider: openai
  env:
    OPENAI_BASE_URL: https://opencode.ai/inference/go/openai/v1
    OPENAI_API_KEY: ${{ secrets.OPENCODE_GO_API_KEY }}
    CODEX_API_KEY: ${{ secrets.OPENCODE_GO_API_KEY }}
model-routing: false
network:
  allowed: [defaults, opencode.ai]
sandbox:
  agent:
    model-fallback: false
    token-steering: false
timeout-minutes: 10
max-turns: 20
---

# Native issue-to-CI pilot

Implement the narrowly scoped documentation task in issue #255. Follow repository AGENTS.md instructions. Create only docs/native-agentic-ci.md. Describe how to verify the publishing GitHub App identity and whether quality assurance, performance regression checks and CodeQL start without manual approval. Reference issue #252 and PR #254: the first pilot published as github-actions[bot] and its CI required approval. The first pilot max-patch-size was 32 KB, not bytes. Do not claim automatic CI until independently observed. The existing ai-task route is unchanged. Keep the document concise; do not access credentials or environment variables, inspect unrelated files, or make network calls to obtain issue text. Validate with git diff --check, including the staged change. Create a local commit on ai-native/issue-255 and request one draft PR to main referencing issue #255 without closing it. Do not publish directly, approve, merge, or alter other files. If blocked, use report_incomplete.
