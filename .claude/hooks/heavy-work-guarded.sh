#!/usr/bin/env bash
# Claude Code PreToolUse hook (.claude/settings.json): heavy work goes through scripts/guard.sh.
#
# Refuses, for an AI agent working in this repository, a shell command that compiles, tests, checks
# types, lints, builds a site or an image without the guard in front of it, and one that turns the
# guard off. `make` targets and the repository's scripts go through the guard by themselves.
# AGENTS.md, "Memory and processors", says why: such commands side by side have taken a whole
# computer down. Reads the hook's JSON on stdin; prints a deny decision or nothing.
set -uo pipefail

input=$(cat)
[ "$(jq -r '.tool_name // ""' <<<"$input")" = Bash ] || exit 0
text=$(jq -r '.tool_input.command // ""' <<<"$input")

deny() {
  jq -n --arg reason "$1" '{hookSpecificOutput: {hookEventName: "PreToolUse", permissionDecision: "deny", permissionDecisionReason: $reason}}'
  exit 0
}
why="Put the guard in front (scripts/guard.sh run -- COMMAND) or use the make target: one heavy command at a time, within half of this computer (AGENTS.md, Memory and processors)."

# One command per line: comments out, what a guarded shell runs (guard.sh run -- bash -c '...') out,
# then a cut at every separator. A heredoc's text is cut the same way, which can only refuse more.
commands=$(
  grep -v '^[[:space:]]*#' <<<"$text" | tr '\n' '\001' \
    | sed -E "s/(guard\.sh run[^'\"\x01;|&]*)'[^']*'/\1/g; s/(guard\.sh run[^'\"\x01;|&]*)\"[^\"]*\"/\1/g" \
    | sed -E 's/\\\x01/ /g; s/(&&|\|\||[;|&()`])/\x01/g' | tr '\001' '\n'
)

start='(^|[[:space:]/"'"'"'])'
rust="${start}cargo([[:space:]]+\\+[^[:space:]]+)?([[:space:]]+-[^[:space:]]+)*[[:space:]]+(build|b|check|c|clippy|test|t|run|r|nextest|bench|doc|install|rustc|fix)([[:space:]\"']|\$)"
web="${start}(vitest|playwright|next|wxt|vitepress|expo|turbo|tsc|eslint)([[:space:]]+-[^[:space:]]+)*([[:space:]]+(run|test|build|export|\\.|src|e2e|-)[^[:space:]]*|[[:space:]]*\$|[[:space:]]+[0-9]?>)"
pnpm="${start}(pnpm|npm|npx|yarn)[[:space:]](.*[[:space:]])?(test|build|typecheck|lint|vitest|tsc|eslint)([[:space:]\"':]|\$)"
image="${start}(docker|podman)[[:space:]]+(buildx[[:space:]]+(build|bake)|build|image[[:space:]]+(build|save)|save|compose[[:space:]](.*[[:space:]])?build)([[:space:]]|\$)"
# A command that only reads, or whose words are a message.
reads='^[[:space:]]*(git|gh|grep|egrep|rg|sed|awk|cat|head|tail|less|ls|find|echo|printf|which|command|pgrep|pkill|ps|jq|diff|wc|tee|cp|mv|mkdir|chmod|touch)([[:space:]]|$)'

while IFS= read -r line; do
  [[ "$line" =~ [^[:space:]] ]] || continue
  if grep -Eq '(^|[[:space:]])BRAGNAN_GUARD(_ACTIVE)?=' <<<"$line"; then
    deny "Refused: this turns the guard of heavy commands off. $why"
  fi
  grep -Eq 'guard\.sh run|'"$reads" <<<"$line" && continue
  if grep -Eq "$rust|$web|$pnpm|$image" <<<"$line"; then
    deny "Refused: \"$(sed -E 's/^[[:space:]]+//' <<<"$line" | cut -c1-80)\" is heavy and runs without limits. $why"
  fi
done <<<"$commands"
exit 0
