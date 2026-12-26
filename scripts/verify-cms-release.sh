#!/usr/bin/env bash
# Check authenticated GitHub metadata, not artifacts from the triggering run.
# Exit 3 means the exact revision is not eligible for publication.
set -euo pipefail

[[ "$TARGET_SHA" =~ ^[0-9a-f]{40}$ ]]
[[ "$GH_REPO" == Luminovia-Training-Consulting/Luminovia-Management-Tool ]]
[[ $# == 0 || ( $# == 1 && "$1" == --current-main ) ]]

require_current_main() {
  local current
  current="$(gh api "repos/$GH_REPO/branches/main" --jq '.commit.sha')" || return 1
  [[ "$current" =~ ^[0-9a-f]{40}$ ]] || return 1
  if [[ "$current" != "$TARGET_SHA" ]]; then
    printf '%s\n' 'The target is no longer current main.' >&2
    exit 3
  fi
}

require_current_main
if [[ $# == 1 ]]; then
  exit 0
fi
# Repository branch permissions authorise pushes to main. The release gate
# attests the exact tested head, regardless of how its commit entered main.
for workflow in ci.yml security.yml; do
  runs="$(gh api --paginate "repos/$GH_REPO/actions/workflows/$workflow/runs?branch=main&event=push&head_sha=$TARGET_SHA&per_page=100")" || exit 1
  state="$(jq -sr --arg repo "$GH_REPO" --arg sha "$TARGET_SHA" --arg path ".github/workflows/$workflow" '
    (if type != "array" or any(.[]; type != "object" or (.workflow_runs | type != "array"))
      then error("invalid workflow runs response") else [.[].workflow_runs[]] end)
    | map(select(.head_sha == $sha and .head_branch == "main" and .event == "push"
      and .path == $path and .repository.full_name == $repo and .head_repository.full_name == $repo))
    | sort_by(.created_at, .id) | last // {}
    | if .status == "completed" then (.conclusion // "missing") else (.status // "missing") end
  ' <<< "$runs")" || exit 1
  if [[ "$state" != success ]]; then
    printf '%s did not pass for %s (%s).\n' "$workflow" "$TARGET_SHA" "$state" >&2
    exit 3
  fi
done

require_current_main
