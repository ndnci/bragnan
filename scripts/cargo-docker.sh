#!/usr/bin/env bash
# Runs cargo inside the official Rust image when no native C toolchain is available.
# Caches (registry, git, target) persist in named Docker volumes; the repository is bind-mounted.
# Usage: scripts/cargo-docker.sh <cargo args...>
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IMAGE="${BRAGNAN_RUST_IMAGE:-rust:1.100.1-trixie}"
TTY_FLAGS=()
[ -t 1 ] && TTY_FLAGS=(-t)
exec docker run --rm -i "${TTY_FLAGS[@]}" \
  --network host \
  --user "$(id -u):$(id -g)" \
  -e CARGO_HOME=/cargo \
  -e CARGO_TARGET_DIR=/work/target \
  -e DATABASE_URL -e TEST_DATABASE_URL -e RUST_LOG -e RUST_BACKTRACE \
  -v bragnan-cargo-home:/cargo \
  -v bragnan-rustup-home:/usr/local/rustup \
  -v "$ROOT":/work -w /work \
  "$IMAGE" cargo "$@"
