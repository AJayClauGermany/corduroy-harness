#!/usr/bin/env bash
# Whether the jobs of a workflow run let what follows go ahead: every one that is done
# passed, but for macOS jobs GitHub had no machine for. Such a job is cancelled after some
# fifteen minutes with no runner ever given to it; one that ran and failed, or was stopped
# while it ran, holds everything up as any other does.
#
#   gh api "repos/$REPO/actions/runs/$RUN/jobs?per_page=100" | scripts/jobs-passed.sh
#
# Reads the API's answer and prints a line for each job in the way or left out. Exits 0 when
# nothing is in the way. For .github/workflows/release.yml, until 1.0: from then on a build
# without macOS is not one to publish (docs/how-to/install-a-build.md).
set -euo pipefail

jq -r '
  def missed: .conclusion == "cancelled" and (.runner_id // 0) == 0
    and (.name | test("macos"; "i"));
  [.jobs[] | select(.status == "completed")]
  | if length == 0 then "in the way: no job is done"
    else .[] | select(.conclusion != "success")
      | if missed then "left out: \(.name) (no runner took it)"
        else "in the way: \(.name) (\(.conclusion))" end
    end
' | {
  held=0
  while read -r line; do
    echo "$line"
    case "$line" in "in the way:"*) held=1 ;; esac
  done
  exit "$held"
}
