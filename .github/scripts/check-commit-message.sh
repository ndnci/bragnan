#!/bin/sh
# Check a commit message, or a pull request title, against the project's convention:
#
#   type(optional-scope)!: summary in English
#
# type is one of feat, fix, docs, style, refactor, perf, test, build, ci, chore or revert; the
# first line is at most 100 characters; the whole message is in English (no accented letters);
# no co-author trailer: commits are not attributed to tools or to people who did not write them.
# Used by the commit-msg hook (.githooks/commit-msg) and by the "PR title" workflow, because the
# pull request title becomes the commit message on main.
#
#   check-commit-message.sh FILE
set -eu
message=$(grep -v '^#' "$1" || true)
subject=$(printf '%s\n' "$message" | sed -n '1p')

# Commits that Git writes itself, and the fixup commits that a rebase folds away.
case "$subject" in
  "Merge "* | "Revert \""* | "fixup! "* | "squash! "* | "amend! "*) exit 0 ;;
esac

fail() {
  printf 'Invalid commit message: %s\n  %s\n' "$1" "$subject" >&2
  printf 'Expected: type(scope): summary, in English, e.g. "fix(cli): keep the exit code on errors".\n' >&2
  printf 'Types: feat fix docs style refactor perf test build ci chore revert\n' >&2
  exit 1
}

printf '%s\n' "$subject" |
  grep -Eq '^(feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert)(\([a-z0-9][a-z0-9._/-]*\))?!?: [^ ]' ||
  fail "it does not follow Conventional Commits"
[ "$(printf '%s' "$subject" | wc -m)" -le 100 ] || fail "the first line is longer than 100 characters"
if printf '%s\n' "$message" |
  grep -Eq '(à|â|ä|á|ã|ç|é|è|ê|ë|í|ì|î|ï|ñ|ó|ò|ô|ö|õ|ú|ù|û|ü|ý|ÿ|œ|æ|À|Â|Ä|Á|Ç|É|È|Ê|Ë|Î|Ï|Ô|Ö|Ù|Û|Ü|Œ|Æ)'; then
  fail "it contains accented letters; write it in English"
fi
if printf '%s\n' "$message" | grep -Eiq '^[[:space:]]*co-authored-by:'; then
  fail "it has a Co-authored-by trailer; remove it (AGENTS.md, working rule 3)"
fi
