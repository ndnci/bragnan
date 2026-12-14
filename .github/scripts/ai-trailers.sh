#!/bin/sh
# AI assistance is disclosed with an `Assisted-by:` trailer, never a `Co-authored-by:` one: GitHub
# lists every co-author as a contributor of the repository (AGENTS.md, working rule 3).
#
#   ai-trailers.sh FILE           turn an AI tool's Co-authored-by trailers into Assisted-by, in place
#   ai-trailers.sh --check FILE   print them and fail instead
#
# "Co-authored-by: Claude Opus 5.5 <noreply@anthropic.com>" becomes "Assisted-by: Claude Opus 5.5":
# the name keeps the model. A tool is recognised by the address it signs with; people keep their
# Co-authored-by trailers. Used by the commit-msg hook (.githooks/commit-msg) and by the "PR title"
# workflow, which checks the commits of every pull request.
set -eu

check=0
if [ "${1:-}" = "--check" ]; then
  check=1
  shift
fi
file=$1

# Lower case. Claude Code, OpenAI's tools, Cursor, aider and GitHub Copilot's coding agent.
AI_ADDRESSES='<[^>]*(@anthropic\.com|@openai\.com|@cursor\.com|@aider\.chat|\+copilot@users\.noreply\.github\.com)>'
export AI_ADDRESSES

if [ "$check" = 1 ]; then
  found=$(awk '
    { low = tolower($0) }
    low ~ /^[[:space:]]*co-authored-by:/ && low ~ ENVIRON["AI_ADDRESSES"] { print }
  ' "$file")
  [ -z "$found" ] && exit 0
  printf '%s\n' "$found"
  exit 1
fi

tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
awk '
  { low = tolower($0) }
  low ~ /^[[:space:]]*co-authored-by:/ && low ~ ENVIRON["AI_ADDRESSES"] {
    name = $0
    sub(/^[[:space:]]*[^:]*:[[:space:]]*/, "", name)
    address = name
    sub(/[[:space:]]*<[^>]*>[[:space:]]*$/, "", name)
    if (name == "") name = address
    print "Assisted-by: " name
    next
  }
  { print }
' "$file" >"$tmp"
if ! cmp -s "$tmp" "$file"; then
  cat "$tmp" >"$file"
  echo "commit-msg: AI co-author trailers turned into Assisted-by (AGENTS.md, working rule 3)." >&2
fi
