#!/bin/sh
# What follows the full run of main, or of a release branch, once it has ended (main-health.yml, ADR-0131).
#
#   sh .github/scripts/branch-health.sh decide CONCLUSION ATTEMPT    prints what to do
#   sh .github/scripts/branch-health.sh apply                         does it, with gh
#
# What to do is one of:
#   again     the run failed for the first time: its failed jobs are run once more, and only once
#   red       it failed again: an issue says so, and until a full run passes every pull request runs every job
#   green     it passed: the issue, if there is one, is closed
#   nothing   it was cancelled or skipped
# A run that passes the second time had a check that does not always give the same answer: `apply` writes
# which one in an issue of its own, so that it is seen and repaired.
#
# `apply` reads RUN_ID, ATTEMPT, CONCLUSION, BRANCH, SHA, SUBJECT and RUN_URL from the environment, and
# GITHUB_REPOSITORY and GH_TOKEN as every step of a workflow has them.
set -eu

decide() {
  case "$1" in
    success) echo green ;;
    failure | timed_out | startup_failure)
      if [ "$2" -le 1 ]; then echo again; else echo red; fi
      ;;
    *) echo nothing ;;
  esac
}

# The jobs of one attempt of the run that did not pass, as a list. "CI ok" only repeats the others.
failed_jobs() {
  gh api --paginate "repos/$GITHUB_REPOSITORY/actions/runs/$RUN_ID/attempts/$1/jobs?per_page=100" \
    --jq '.jobs[] | select(.conclusion == "failure" or .conclusion == "timed_out" or .conclusion == "cancelled")
      | select(.name != "CI ok") | "- \(.name)"'
}

# The number of the open issue with this label and this title, or nothing.
open_issue() {
  gh issue list --state open --label "$1" --limit 100 --json number,title |
    jq -r --arg title "$2" '[.[] | select(.title == $title)][0].number // empty'
}

# How the newest finished full run of the branch ended.
branch_state() {
  gh api "repos/$GITHUB_REPOSITORY/actions/workflows/ci.yml/runs?branch=$BRANCH&event=push&status=completed&per_page=20" \
    --jq '[.workflow_runs[].conclusion | select(. == "success" or . == "failure" or . == "timed_out")][0] // "unknown"'
}

apply() {
  what=$(decide "$CONCLUSION" "$ATTEMPT")
  short=$(printf '%s' "$SHA" | cut -c1-8)
  # Shown as code: nothing in the title of a commit is a mention, a link or formatting.
  SUBJECT=$(printf '%s' "$SUBJECT" | tr -d '`')
  commit="[\`$short\`](https://github.com/$GITHUB_REPOSITORY/commit/$SHA) (\`$SUBJECT\`)"
  red_title="The checks of $BRANCH fail"
  unstable_title="Checks that pass when they are run again"
  body=$(mktemp)
  echo "The full run of $BRANCH for $short ended with \"$CONCLUSION\" (attempt $ATTEMPT): $what."

  case "$what" in
    again)
      gh run rerun "$RUN_ID" --failed
      ;;
    red)
      {
        echo "The full run of \`$BRANCH\` failed twice for $commit: $RUN_URL"
        echo
        echo "Jobs that did not pass:"
        echo
        failed_jobs "$ATTEMPT"
        echo
        echo "Until a full run of \`$BRANCH\` passes, every pull request to it runs every job, and no version"
        echo "is published from a commit whose run failed (ADR-0131)."
        echo
        echo "What to do: a pull request that repairs it, or that reverts the commit. If the code is not the"
        echo "cause (a runner, a download), run the failed jobs again from the page of the run. This issue"
        echo "closes by itself when a full run of \`$BRANCH\` passes."
      } >"$body"
      number=$(open_issue main-red "$red_title")
      if [ -n "$number" ]; then
        gh issue comment "$number" --body-file "$body"
      else
        gh label create main-red --color B60205 \
          --description "The full run of a branch failed after a merge" 2>/dev/null || true
        gh issue create --title "$red_title" --label main-red --body-file "$body"
      fi
      ;;
    green)
      if [ "$ATTEMPT" -gt 1 ]; then
        before=$(failed_jobs "$((ATTEMPT - 1))")
        if [ -n "$before" ]; then
          {
            echo "On \`$BRANCH\`, for $commit, these jobs failed, then passed when they were run again on the"
            echo "same commit: $RUN_URL"
            echo
            echo "$before"
          } >"$body"
          number=$(open_issue unstable-check "$unstable_title")
          if [ -n "$number" ]; then
            gh issue comment "$number" --body-file "$body"
          else
            gh label create unstable-check --color F9D0C4 \
              --description "A check that does not always give the same answer" 2>/dev/null || true
            {
              echo
              echo "A check that fails without a change of the code hides the day it fails for a reason, and"
              echo "holds a version back. Each one is repaired, never run again until it passes; close this"
              echo "issue once the ones listed here are."
            } >>"$body"
            gh issue create --title "$unstable_title" --label unstable-check --body-file "$body"
          fi
        fi
      fi
      # An older run that ends after a newer one failed does not make the branch green.
      number=$(open_issue main-red "$red_title")
      if [ -n "$number" ] && [ "$(branch_state)" = success ]; then
        gh issue close "$number" --comment "A full run of \`$BRANCH\` passes again, for $commit: $RUN_URL"
      fi
      ;;
  esac
  rm -f "$body"
}

case "${1:-}" in
  decide) decide "$2" "$3" ;;
  apply) apply ;;
  *)
    echo "usage: $0 decide CONCLUSION ATTEMPT | apply" >&2
    exit 2
    ;;
esac
