#!/bin/sh
# Waits for the full run of ci.yml on a commit, and fails when it did not pass (ADR-0131). The Release and
# Images workflows publish a version only after it; after a merge, it says when the work is really done.
#
#   sh .github/scripts/wait-for-ci.sh COMMIT [MINUTES]    waits MINUTES at most (90 unless given)
#   sh .github/scripts/wait-for-ci.sh --verdict FILE      the verdict for the runs of a commit, as the API lists them
#
# A full run is the run of a branch (a merge into main or into a release branch), or one started by hand on
# any commit with "Run workflow": a pull request's run may leave the long jobs out. The verdict is one of:
#   pass   the newest full run of the commit passed
#   wait   there is none yet, it is still running, or it failed once and its failed jobs are run once more
#          (main-health.yml does that)
#   fail   it failed twice, or was cancelled
#
# It needs gh and jq, GH_TOKEN, and GITHUB_REPOSITORY outside of a workflow when the folder is not a clone.
set -eu

verdict() {
  jq -r '
    [.workflow_runs[] | select(.event == "push" or .event == "workflow_dispatch")]
    | sort_by(.created_at) | last
    | if . == null then "wait"
      elif .status != "completed" then "wait"
      elif .conclusion == "success" then "pass"
      elif (.conclusion == "failure" or .conclusion == "timed_out") and .event == "push" and .run_attempt < 2 then "wait"
      else "fail" end' "$1"
}

if [ "${1:-}" = --verdict ]; then
  verdict "$2"
  exit 0
fi

commit=${1:?usage: wait-for-ci.sh COMMIT [MINUTES]}
minutes=${2:-90}
repository=${GITHUB_REPOSITORY:-$(gh repo view --json nameWithOwner --jq .nameWithOwner)}
runs=$(mktemp)
trap 'rm -f "$runs"' EXIT

# One light request a minute, and an end: MINUTES.
waited=0
while :; do
  gh api "repos/$repository/actions/workflows/ci.yml/runs?head_sha=$commit&per_page=50" >"$runs"
  page=$(jq -r '[.workflow_runs[] | select(.event == "push" or .event == "workflow_dispatch")] | sort_by(.created_at) | last | .html_url // "no full run yet"' "$runs")
  case "$(verdict "$runs")" in
    pass)
      echo "The full run of $commit passed: $page"
      exit 0
      ;;
    fail)
      echo "The full run of $commit did not pass: $page" >&2
      echo "Nothing is published from this commit. Repair it in a new commit, or, when the code is not the cause," >&2
      echo "run the failed jobs again from that page, then this again." >&2
      exit 1
      ;;
  esac
  if [ "$waited" -ge "$minutes" ]; then
    echo "The full run of $commit has not ended after $minutes minutes: $page" >&2
    exit 1
  fi
  [ "$waited" -gt 0 ] || echo "Waiting for the full run of $commit ($page)."
  sleep 60
  waited=$((waited + 1))
done
