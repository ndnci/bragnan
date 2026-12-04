#!/usr/bin/env bash
# Runs API, worker and web app together. Ctrl-C stops these processes (infrastructure keeps running).
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"
load_env
CARGO="${CARGO:-$(command -v cc >/dev/null && echo cargo || echo scripts/cargo-docker.sh)}"
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done; wait 2>/dev/null || true; }
trap cleanup EXIT INT TERM
$CARGO run -p bragnan-api & pids+=($!)
$CARGO run -p bragnan-worker & pids+=($!)
if [ -f apps/web/package.json ]; then pnpm --filter @bragnan/web dev & pids+=($!); fi
wait -n "${pids[@]}"
