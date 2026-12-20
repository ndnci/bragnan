#!/usr/bin/env bash
# Runs cargo inside the official Rust image when no native C toolchain is available.
# Caches (registry, git, target) persist in named Docker volumes; the repository is bind-mounted.
# Usage: scripts/cargo-docker.sh <cargo args...>
#
# A computer that can build natively builds natively: a build in a container is slower and easy to
# forget (AGENTS.md, Disk space). BRAGNAN_CARGO_DOCKER=1 (make CARGO_MODE=docker) asks for it anyway.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
. "$ROOT/scripts/lib.sh"
under_guard -- "$@"
if [ "${BRAGNAN_CARGO_DOCKER:-0}" != 1 ] && host="$(host_cargo)" && [ -n "$host" ] && "$host" --version >/dev/null 2>&1; then
  die "this computer builds Rust itself ($host): run cargo there, or set BRAGNAN_CARGO_DOCKER=1 to build in the Rust image anyway"
fi
IMAGE="${BRAGNAN_RUST_IMAGE:-rust:1.100.1-trixie}"
TTY_FLAGS=()
[ -t 1 ] && TTY_FLAGS=(-t)
NAME_FLAGS=()
[ -n "${BRAGNAN_DOCKER_NAME:-}" ] && NAME_FLAGS=(--name "$BRAGNAN_DOCKER_NAME")
# shellcheck disable=SC2046 # several flags
exec docker run --rm -i $(docker_limits) "${TTY_FLAGS[@]}" "${NAME_FLAGS[@]}" \
  --network host \
  --user "$(id -u):$(id -g)" \
  -e CARGO_HOME=/cargo \
  -e CARGO_TARGET_DIR=/work/target \
  -e DATABASE_URL -e TEST_DATABASE_URL -e RUST_LOG -e RUST_BACKTRACE \
  -e BRAGNAN_MODE -e BRAGNAN_PUBLIC_URL -e BRAGNAN_BIND_ADDR -e BRAGNAN_MASTER_KEY_FILE -e BRAGNAN_LOG_FORMAT \
  -e BRAGNAN_OIDC_ISSUER -e BRAGNAN_OIDC_CLIENT_ID -e BRAGNAN_OIDC_CLIENT_SECRET -e BRAGNAN_OIDC_NAME \
  -e BRAGNAN_MAIL_PRIVATE_HOSTS -e BRAGNAN_TELEGRAM_BOT_TOKEN -e BRAGNAN_TELEGRAM_API_URL -e BRAGNAN_MCP_PRIVATE -e BRAGNAN_API_PRIVATE -e BRAGNAN_CHATGPT_ISSUER -e BRAGNAN_CHATGPT_API_URL -e BRAGNAN_OPENROUTER_URL -e BRAGNAN_IMPORT_SSH_PRIVATE_HOSTS \
  -e CARGO_BUILD_JOBS -e BRAGNAN_TEST_EMBEDDING_CATALOG -e BRAGNAN_MANAGER_URL -e BRAGNAN_MANAGER_TOKEN \
  -v bragnan-cargo-home:/cargo \
  -v bragnan-rustup-home:/usr/local/rustup \
  -v "$ROOT":/work -w /work \
  "$IMAGE" cargo "$@"
