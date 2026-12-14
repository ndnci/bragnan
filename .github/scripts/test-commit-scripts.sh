#!/bin/sh
# Tests of ai-trailers.sh and check-ai-disclosure.sh. Run by the "PR title" workflow.
#
#   sh .github/scripts/test-commit-scripts.sh
set -eu

dir=$(dirname "$0")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
failures=0

fail() {
  echo "FAIL: $1" >&2
  failures=$((failures + 1))
}

# ai-trailers.sh: rewrite MESSAGE, compare with EXPECTED.
rewrites() {
  printf '%s\n' "$2" >"$tmp/message"
  sh "$dir/ai-trailers.sh" "$tmp/message" 2>/dev/null
  [ "$(cat "$tmp/message")" = "$3" ] || fail "$1: got [$(cat "$tmp/message")]"
}

rewrites "Claude Code keeps its model" \
  "$(printf 'feat: x\n\nCo-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>')" \
  "$(printf 'feat: x\n\nAssisted-by: Claude Opus 5.5')"
rewrites "Cursor" \
  "$(printf 'fix: y\n\nCo-authored-by: Cursor Agent <cursoragent@cursor.com>')" \
  "$(printf 'fix: y\n\nAssisted-by: Cursor Agent')"
rewrites "GitHub Copilot" \
  "$(printf 'fix: y\n\nCo-authored-by: Copilot <198982749+Copilot@users.noreply.github.com>')" \
  "$(printf 'fix: y\n\nAssisted-by: Copilot')"
rewrites "aider, among other trailers" \
  "$(printf 'fix: y\n\nRefs: #4\nCo-authored-by: aider (gpt-5) <aider@aider.chat>\nSigned-off-by: A <a@b.c>')" \
  "$(printf 'fix: y\n\nRefs: #4\nAssisted-by: aider (gpt-5)\nSigned-off-by: A <a@b.c>')"
rewrites "a person stays a co-author" \
  "$(printf 'fix: y\n\nCo-authored-by: Claude Dupont <claude.dupont@example.org>')" \
  "$(printf 'fix: y\n\nCo-authored-by: Claude Dupont <claude.dupont@example.org>')"
rewrites "a message without trailers is unchanged" "docs: z" "docs: z"

# ai-trailers.sh --check: fails on an AI co-author, passes otherwise.
printf 'feat: x\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>\n' >"$tmp/message"
if sh "$dir/ai-trailers.sh" --check "$tmp/message" >/dev/null; then fail "--check passes an AI co-author"; fi
printf 'feat: x\n\nAssisted-by: Claude Opus 5.5\nCo-authored-by: Ana <ana@example.org>\n' >"$tmp/message"
sh "$dir/ai-trailers.sh" --check "$tmp/message" >/dev/null || fail "--check rejects Assisted-by or a person"

# check-ai-disclosure.sh: DESCRIPTION, then pass or fail.
disclosure() {
  printf '%s\n' "$2" >"$tmp/body"
  if sh "$dir/check-ai-disclosure.sh" "$tmp/body" 2>/dev/null; then got=pass; else got=fail; fi
  [ "$got" = "$3" ] || fail "disclosure, $1: $got"
}

template=$(cat "$dir/../pull_request_template.md")
disclosure "the bare template" "$template" fail
disclosure "no section" "$(printf '## Why\n\nBecause.\n')" fail
disclosure "None" "$(printf '%s\n\nNone\n' "$template")" pass
disclosure "a tool and model" "$(printf '%s\nClaude Code with Claude Opus 5.5: the tests.\n' "$template")" pass
disclosure "empty, then another section" "$(printf '## AI assistance\n\n## Notes\n\nText.\n')" fail
disclosure "filled, then another section" "$(printf '## AI assistance\r\n\r\nNone\r\n\r\n## Notes\r\n')" pass
disclosure "only a comment" "$(printf '## AI assistance\n\n<!-- Claude -->\n')" fail

if [ "$failures" != 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "commit scripts: all tests pass"
