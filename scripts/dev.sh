#!/usr/bin/env bash
# Runs API, worker and web app together. Ctrl-C stops these processes (infrastructure keeps running).
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"
load_env
# Real models and the code sandbox run only in the dev VM (ADR-0037). On this computer the
# offline model of demo mode answers instead; `make dev-vm` runs this same loop in the VM.
if [ ! -f /etc/bragnan/dev-vm ] && [ "${BRAGNAN_MODE:-development}" != test ]; then
  export BRAGNAN_MODE=demo
  unset BRAGNAN_SANDBOX_URL
  c_info "on this computer: demo mode with the offline model; real models run in the dev VM (make dev-vm)"
fi
CARGO="${CARGO:-$(host_cargo)}"
CARGO="${CARGO:-scripts/cargo-docker.sh}"
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done; wait 2>/dev/null || true; }
trap cleanup EXIT INT TERM
# Once, before the two builds below: a fresh rustup installs the toolchain of
# rust-toolchain.toml on first use, and two installs at the same time trip over each other.
$CARGO --version >/dev/null
$CARGO run -p bragnan-api & pids+=($!)
$CARGO run -p bragnan-worker & pids+=($!)
if [ -f apps/web/package.json ]; then pnpm --filter @bragnan/web dev & pids+=($!); fi
wait -n "${pids[@]}"
