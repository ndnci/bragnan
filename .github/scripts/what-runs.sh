#!/bin/sh
# Which jobs a run of ci.yml has (ADR-0131). Prints one `name=true` or `name=false` line for each
# condition of the workflow (code, kits, e2e, install), then `why=`, one sentence for the run's summary.
#
#   sh .github/scripts/what-runs.sh            the run of a branch: every job
#   sh .github/scripts/what-runs.sh FILES      a pull request; FILES lists the files it changes, one per line
#
# For a pull request, from the environment:
#   HEAD_REPOSITORY, REPOSITORY   where its branch is, and this repository
#   AUTHOR_KIND                   "Bot" when a program opened it
#   LABELS                        its labels, one per line
#   BASE, BASE_STATE              the branch it goes to, and how the newest finished full run of that branch
#                                 ended ("success", or anything else)
#
# The two long jobs, the end-to-end story and the installer, are left to the run of the merge when the
# pull request is a branch of the repository, changes neither, and its base branch passes. In doubt, they run.
set -eu

if [ $# -eq 0 ]; then
  printf 'code=true\nkits=true\ne2e=true\ninstall=true\n'
  echo "why=The run of a branch has every job."
  exit 0
fi
files=$1

changes() { grep -Eq "$1" "$files"; }

code=false
kits=false
e2e=false
install=false

# Documentation-only pull requests skip the build and test jobs.
if grep -Eqv '^(docs/|scripts/screenshots/|\.github/workflows/(docs|screenshots[^/]*)\.yml$)|\.md$' "$files"; then
  code=true
fi
if changes '^(kits/kits\.json|scripts/check-kits\.mjs|deploy/docker/sandbox-workshop\.Dockerfile)$'; then
  kits=true
fi

if [ "$code" = false ]; then
  why="Only documentation and screenshot files changed: no build and no test."
else
  all=""
  if [ "${HEAD_REPOSITORY:-}" != "${REPOSITORY:-unknown}" ]; then
    all="its branch is in another repository"
  elif [ "${AUTHOR_KIND:-}" = Bot ]; then
    all="a program opened it"
  elif printf '%s\n' "${LABELS:-}" | grep -qx 'full-ci'; then
    all="it has the label full-ci"
  elif [ "${BASE_STATE:-unknown}" != success ]; then
    all="the newest finished full run of ${BASE:-its base branch} did not pass"
  fi

  if [ -n "$all" ]; then
    e2e=true
    install=true
    why="Every job runs: $all."
  else
    # What the two jobs are made of. The workflow itself and this script decide for both.
    if changes '^\.github/(workflows/ci\.yml$|actions/|scripts/what-runs\.sh$)'; then
      e2e=true
      install=true
    fi
    if changes '^(apps/web/e2e/|apps/web/playwright\.config\.ts$|scripts/e2e\.sh$)'; then
      e2e=true
    fi
    if changes '^(deploy/|scripts/(test-install|test-update|test-aio|test-platform-templates|fill-template)\.|make/docker\.mk$|\.dockerignore$)'; then
      install=true
    fi
    after="after the merge, in the full run of ${BASE:-the base branch} (ADR-0131)"
    case "$e2e,$install" in
      true,true) why="The end-to-end story and the installer run: this pull request changes them." ;;
      true,false) why="The end-to-end story runs: this pull request changes it. The installer runs $after." ;;
      false,true) why="The installer runs: this pull request changes it. The end-to-end story runs $after." ;;
      *) why="The end-to-end story and the installer run $after: this pull request changes neither." ;;
    esac
  fi
fi

printf 'code=%s\nkits=%s\ne2e=%s\ninstall=%s\n' "$code" "$kits" "$e2e" "$install"
echo "why=$why"
