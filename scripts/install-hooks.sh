#!/bin/sh
set -eu

# core.hooksPath is shared by every worktree, so always point it at the main
# worktree's hooks. A linked worktree can be deleted at any time; its copy of
# .githooks must never be the configured location.
main_worktree=$(
  git worktree list --porcelain |
    sed -n 's/^worktree //p' |
    head -n 1
)
if [ -z "$main_worktree" ]; then
  echo "Could not determine the main Git worktree." >&2
  exit 1
fi

hooks_dir="$main_worktree/.githooks"
if [ ! -d "$hooks_dir" ]; then
  echo "Git hooks directory not found: $hooks_dir" >&2
  exit 1
fi

chmod +x "$hooks_dir/pre-commit" "$hooks_dir/pre-push"
git config core.hooksPath "$hooks_dir"

configured_path=$(git config --get core.hooksPath)
resolved_path=$(git rev-parse --git-path hooks)
echo "Rudiment Git hooks installed from $hooks_dir"
echo "Configured core.hooksPath: $configured_path"
echo "Resolved hooks path (git rev-parse --git-path hooks): $resolved_path"

for hook in pre-commit pre-push; do
  hook_path="$hooks_dir/$hook"
  if [ ! -x "$hook_path" ]; then
    echo "Hook is not executable: $hook_path" >&2
    exit 1
  fi
  echo "Executable hook: $hook_path"
done
