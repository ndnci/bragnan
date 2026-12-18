#!/usr/bin/env bash
# Tests of builds-stay-visible.sh: what it refuses and what it lets through.
# The commands are put together from pieces, so that this file does not trip the hook itself.
set -uo pipefail
hook="$(dirname "$0")/builds-stay-visible.sh"
d=docker
c=cargo
v=-v
t=target
failures=0

check() { # expected tool text [path]
  local out got
  out=$(jq -n --arg t "$2" --arg x "$3" --arg p "${4:-}" '
    if $t == "Bash" then {tool_name: $t, tool_input: {command: $x}}
    elif $t == "Write" then {tool_name: $t, tool_input: {content: $x, file_path: $p}}
    else {tool_name: $t, tool_input: {new_string: $x, file_path: $p}} end' | "$hook")
  if grep -q '"permissionDecision": "deny"' <<<"$out"; then got=deny; else got=allow; fi
  if [ "$got" = "$1" ]; then
    printf '  ok    %-5s %s\n' "$got" "$3"
  else
    printf '  FAIL  expected %s, got %s: %s\n' "$1" "$got" "$3"
    failures=$((failures + 1))
  fi
}

echo "refused"
check deny Bash "$d run --rm $v bragnan-agent-$t:/$t rust:1.100.1-trixie $c test"
check deny Bash "$d exec lab-api $c build"
check deny Bash "$d compose -f dev.yml run --rm rust $c check"
check deny Bash "$d volume create bragnan-mp-$t"
check deny Bash "$d run $v builds:/work/$t -w /work rust:1 make"
check deny Bash "git status && $d exec lab $c build"
check deny Write $'#!/bin/sh\nexec '"$d"' run --rm -i rust:1.100.1 '"$c"' "$@"' /tmp/cargo-agent.sh
check deny Edit "exec $d run -e CARGO_TARGET_DIR=/$t image make" /tmp/build.sh

echo "allowed"
check allow Bash "$c test -p bragnan-db"
check allow Bash "scripts/cargo-docker.sh build"
check allow Bash "$d run --rm -d --name lab-pw mcr.microsoft.com/playwright:v1 npx playwright test"
check allow Bash "$d exec bragnan-dev-postgres-1 psql -U postgres -c 'select 1'"
check allow Bash "git commit -m 'docs: $c in $d run is refused'"
check allow Bash "gh pr create --title t --body '$d exec x $c build'"
check allow Write "exec $d run --rm -i \"\$IMAGE\" $c \"\$@\"" "$PWD/scripts/cargo-docker.sh"
check allow Write "Never: $d exec lab $c build" /tmp/notes.md
check allow Write $'# never: '"$d"' run ... '"$c"$'\necho ok' /tmp/z.sh

if [ "$failures" -eq 0 ]; then echo "all passed"; else echo "$failures failed"; exit 1; fi
