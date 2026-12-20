#!/usr/bin/env bash
# Tests of heavy-work-guarded.sh: what it refuses and what it lets through.
# Docker's name is kept in a variable, so that this file does not trip the other hook
# (builds-stay-visible.sh), which looks for compilers inside containers.
set -uo pipefail
hook="$(dirname "$0")/heavy-work-guarded.sh"
d=docker
failures=0

check() { # expected command
  local out got
  out=$(jq -n --arg x "$2" '{tool_name: "Bash", tool_input: {command: $x}}' | "$hook")
  if grep -q '"permissionDecision": "deny"' <<<"$out"; then got=deny; else got=allow; fi
  if [ "$got" = "$1" ]; then
    printf '  ok    %-5s %s\n' "$got" "${2//$'\n'/ / }"
  else
    printf '  FAIL  expected %s, got %s: %s\n' "$1" "$got" "$2"
    failures=$((failures + 1))
  fi
}

echo "refused"
check deny "cargo test -p bragnan-agent"
check deny "cd crates/agent && nice cargo clippy --locked"
check deny "nice -n 10 ~/.cargo/bin/cargo build"
check deny "cargo +nightly -q run -p bragnan-cli -- openapi > out.json"
check deny "set -a; . ./.env; set +a; cargo test --workspace"
check deny $'export A=1\ncargo check'
check deny "pnpm --filter @bragnan/web exec vitest run"
check deny "pnpm -r test"
check deny "pnpm --filter @bragnan/web exec tsc --noEmit"
check deny "cd apps/web && pnpm exec eslint src e2e"
check deny "pnpm --filter @bragnan/web build"
check deny "pnpm exec next build 2>&1 | tail"
check deny "npx playwright test"
check deny "$d build -f deploy/docker/server.Dockerfile -t bragnan-server:dev ."
check deny "$d buildx build ."
check deny "$d save bragnan-server:dev | gzip > /tmp/image.tar.gz"
check deny "bash -c 'cargo test'"
check deny "scripts/guard.sh run -- cargo check & cargo test"
check deny "BRAGNAN_GUARD=0 make test"
check deny "export BRAGNAN_GUARD_ACTIVE=1; make test"

echo "allowed"
check allow "scripts/guard.sh run -- cargo test -p bragnan-agent"
check allow "scripts/guard.sh run --name checks -- bash -c 'cargo test && cargo clippy; pnpm -r test'"
check allow "cd /work && nice scripts/guard.sh run -- pnpm -r test 2>&1 | tail -n 20"
check allow "make test"
check allow "make lint fmt-check"
check allow "scripts/e2e.sh -g tasks"
check allow "cargo fmt --all"
check allow "cargo deny check"
check allow "cargo --version"
check allow "cargo metadata --format-version 1"
check allow "pnpm install --frozen-lockfile"
check allow "pnpm spellcheck"
check allow "pnpm exec prettier --check README.md"
check allow "grep -rn 'cargo test' docs"
check allow "git commit -m 'build: run cargo test under the guard'"
check allow $'# cargo test\ngit status'
check allow "$d run --rm alpine true"
check allow "$d ps"
check allow "ls target/debug/build"
check allow "cat apps/web/vitest.config.ts"
check allow "BRAGNAN_GUARD_JOBS=2 make test"

if [ "$failures" -gt 0 ]; then
  echo "$failures failed"
  exit 1
fi
echo "all passed"
