#!/bin/sh
set -eu

repository_root=$(git rev-parse --show-toplevel)
cd "$repository_root"

chmod +x .githooks/pre-commit .githooks/pre-push
hooks_path=$(pwd)/.githooks
git config core.hooksPath "$hooks_path"
git_hooks_path=$(git rev-parse --git-path hooks)
echo "Rudiment Git hooks installed from .githooks/"
echo "Configured core.hooksPath: $hooks_path"
echo "Git hooks path (git rev-parse --git-path hooks): $git_hooks_path"
test -x "$hooks_path/pre-commit"
test -x "$hooks_path/pre-push"
echo "Verified executable: $hooks_path/pre-commit"
echo "Verified executable: $hooks_path/pre-push"
