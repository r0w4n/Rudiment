---
name: Native Agentic Workflows issue pilot
on:
  issues:
    types: [labeled]
    names: [ai-native]
  roles: [admin]
if: github.event_name == 'issues' && github.actor == 'r0w4n' && github.event.issue.number == 252 && github.event.issue.state == 'open' && !contains(github.event.issue.labels.*.name, 'ai-task')
permissions:
  contents: read
  issues: read
tools:
  github: false
safe-outputs:
  report-issues: false
  threat-detection:
    report-as-issue: false
    continue-on-error: false
  create-pull-request:
    draft: true
    max: 1
    title-prefix: "[ai-native] "
    base-branch: main
    allowed-branches: ["ai-native/issue-252*"]
    stacked: false
    fallback-as-issue: false
    auto-close-issue: false
    if-no-changes: error
    protected-files: blocked
    allowed-files: ["docs/native-agentic-pilot.md"]
    max-patch-files: 1
    max-patch-size: 32
    github-token: ${{ secrets.GITHUB_TOKEN }}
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

# Native issue implementation pilot

Implement the narrowly scoped documentation task in issue #252. Follow repository AGENTS.md instructions and inspect the existing smoke test source and relevant documentation. The verified smoke run is https://github.com/r0w4n/Rudiment/actions/runs/47707262277. All six jobs passed. The observed agent and detector model was glm-5.3-flash, the agent ran sha256sum successfully and the detector returned a clean verdict. Generic model metadata warnings are not model-switch evidence. Provider billing and upstream session header propagation remain unverified.

Only create or modify docs/native-agentic-pilot.md. Do not modify any application, test, dependency, workflow or agent configuration files. Do not access credentials or make network calls to obtain issue text. Validate the document against the local source and git diff --check. Use local git commits on a branch named ai-native/issue-252; use the create_pull_request safe output to request one draft PR to main referencing issue #252 without a closing keyword. Do not publish any changes yourself, modify issues, approve, merge or mark the PR ready. If blocked, use report_incomplete.
