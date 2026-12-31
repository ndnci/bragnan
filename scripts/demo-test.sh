#!/usr/bin/env bash
# The static demo's own tests (apps/web/demo-e2e): builds the demo as the documentation site does,
# with a recording (the one given, or the latest published on the screenshots branch), and runs
# them in Playwright's official image, so no browser is installed on the host.
# Usage: scripts/demo-test.sh [path/to/demo-data.json] [-- playwright arguments]
set -euo pipefail
. "$(dirname "$0")/lib.sh"
under_guard -- "$@"
cd "$BRAGNAN_ROOT"
PW_VERSION="$(node -p "require('./apps/web/package.json').devDependencies['@playwright/test']")"
DATA=apps/web/public/demo-data.json

if [ $# -gt 0 ] && [ "$1" != "--" ]; then
  cp "$1" "$DATA"
  shift
else
  git fetch -q --depth 1 origin screenshots || die "no recording given and none published yet"
  git show FETCH_HEAD:current/demo-data.json >"$DATA"
fi
[ "${1:-}" = "--" ] && shift
# The recording is an input of the build, never a file of the repository.
trap 'rm -f "$DATA"' EXIT

pnpm --filter @bragnan/maps files
(cd apps/web && BRAGNAN_DEMO_BUILD=1 BRAGNAN_DEMO_BASE_PATH=/demo NEXT_TELEMETRY_DISABLED=1 pnpm exec next build)

# Playwright counts the processors of the computer, not those the guard leaves to the container: half
# of these, as it does by itself, or pages drawn too slowly fail on time. And no more browsers than the
# memory of the container holds: with four of them in 3.7 GiB, Linux stops tabs ("Target crashed").
workers=()
if [ -n "${BRAGNAN_GUARD_CPUS:-}" ]; then
  at_once=$((BRAGNAN_GUARD_CPUS / 2))
  held=$((${BRAGNAN_GUARD_MEMORY_MB:-0} / 1800))
  [ "${BRAGNAN_GUARD_MEMORY_MB:-0}" = 0 ] || [ "$at_once" -le "$held" ] || at_once=$held
  workers=("--workers=$((at_once > 1 ? at_once : 1))")
fi

# shellcheck disable=SC2046 # several flags
docker run --rm $(docker_limits) --network host --ipc=host --user "$(id -u):$(id -g)" -e HOME=/tmp -e CI=1 \
  -v "$BRAGNAN_ROOT":/work -w /work/apps/web \
  "mcr.microsoft.com/playwright:v${PW_VERSION}-noble" \
  node node_modules/@playwright/test/cli.js test --config playwright.demo.config.ts "${workers[@]}" "$@"
