#!/usr/bin/env bash
# Claude Code PreToolUse hook (.claude/settings.json): Rust builds stay on this computer.
#
# Refuses, for an AI agent working in this repository:
#   - a shell command that runs cargo inside a container (docker run/create/exec, compose run/exec),
#     or that mounts a named volume as a cargo target folder;
#   - a shell command that creates a Docker volume for build output;
#   - a file written or edited with such a command in it (a wrapper script would hide it).
# scripts/cargo-docker.sh is the one sanctioned fallback (no C toolchain): it is called by name,
# writes into the repository's own target/, and refuses to run when the host can build.
# AGENTS.md, "Disk space", says why: a build in a container keeps tens of gigabytes where nobody
# looks. Reads the hook's JSON on stdin; prints a deny decision or nothing.
set -uo pipefail

input=$(cat)
tool=$(jq -r '.tool_name // ""' <<<"$input")
case "$tool" in
  Bash) text=$(jq -r '.tool_input.command // ""' <<<"$input"); path="" ;;
  Write) text=$(jq -r '.tool_input.content // ""' <<<"$input"); path=$(jq -r '.tool_input.file_path // ""' <<<"$input") ;;
  Edit) text=$(jq -r '.tool_input.new_string // ""' <<<"$input"); path=$(jq -r '.tool_input.file_path // ""' <<<"$input") ;;
  *) exit 0 ;;
esac

# The sanctioned fallback itself may hold its docker command, and a text that is not run (notes,
# documentation, a pull request description) may describe the rule.
case "$path" in */scripts/cargo-docker.sh | *.md | *.txt | *.json) exit 0 ;; esac

deny() {
  jq -n --arg reason "$1" '{hookSpecificOutput: {hookEventName: "PreToolUse", permissionDecision: "deny", permissionDecisionReason: $reason}}'
  exit 0
}

# Text the shell runs, without comment lines. A git or gh command only carries such text in a
# message (a commit, a pull request), it runs nothing.
code=$(grep -v '^[[:space:]]*#' <<<"$text")
if [ "$tool" = Bash ] && grep -Eq '^[[:space:]]*(git|gh)[[:space:]]' <<<"$code" && ! grep -Eq '&&|;|\|\|' <<<"$code"; then
  exit 0
fi
container='docker([[:space:]]+[-a-z]+)*[[:space:]]+(run|create|exec)\b|docker[[:space:]]+compose\b.*[[:space:]](run|exec)\b|podman[[:space:]]+(run|create|exec)\b'
why="Rust builds run on this computer, never in a container: use make, or ~/.cargo/bin/cargo with CARGO_TARGET_DIR=<main checkout>/target for a worktree (AGENTS.md, Disk space). If the host toolchain is broken, fix it or tell the user; scripts/cargo-docker.sh is the only fallback."

if grep -Eq "$container" <<<"$code" && grep -Eq '(^|[^[:alnum:]_-])cargo([[:space:]]|$|")' <<<"$code"; then
  deny "Refused: cargo inside a container. $why"
fi
# A named volume (not a path) mounted where a build goes: -v NAME:/target, --mount source=NAME,target=/x/target.
if grep -Eq '(-v|--volume)[[:space:]=]+[[:alnum:]][[:alnum:]_.-]*:[^[:space:]]*target' <<<"$code" \
  || grep -Eq 'CARGO_TARGET_DIR=/(target|cargo-target)\b' <<<"$code"; then
  deny "Refused: a Docker volume used as a cargo target folder hides the build from the disk's owner. $why"
fi
if grep -Eq 'docker[[:space:]]+volume[[:space:]]+create\b.*(target|cargo|build|rust)' <<<"$code"; then
  deny "Refused: a Docker volume for build output. $why"
fi
exit 0
