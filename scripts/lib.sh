# Shared helpers for Bragnan scripts. Source, do not execute.
# shellcheck shell=bash
BRAGNAN_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
c_ok() { printf '  \033[32m✓\033[0m %s\n' "$*"; }
c_warn() { printf '  \033[33m!\033[0m %s\n' "$*"; }
c_info() { printf '  · %s\n' "$*"; }
c_err() { printf '  \033[31m✗\033[0m %s\n' "$*"; }
die() { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }
rand_secret() { head -c "${1:-24}" /dev/urandom | base64 | tr -d '/+=\n'; }
load_env() {
  local f="${ENV_FILE:-$BRAGNAN_ROOT/.env}"
  [ -f "$f" ] || die "missing $f (run 'make setup')"
  set -a; # shellcheck disable=SC1090
  . "$f"; set +a
}
compose_dev() { docker compose --env-file "${ENV_FILE:-$BRAGNAN_ROOT/.env}" -f "$BRAGNAN_ROOT/deploy/compose/compose.dev.yml" "$@"; }

# Makes a heavy script run under the guard (scripts/guard.sh), however it was started: call it first,
# with the script's own arguments. Options of the guard go before "--".
#   under_guard -- "$@"        under_guard --alongside -- "$@"
under_guard() {
  [ -z "${BRAGNAN_GUARD_ACTIVE:-}" ] || return 0
  local options=()
  while [ "${1:-}" != -- ]; do
    options+=("$1")
    shift
  done
  shift
  exec "$BRAGNAN_ROOT/scripts/guard.sh" run --name "$(basename "$0")" "${options[@]}" -- \
    "$(cd "$(dirname "$0")" && pwd)/$(basename "$0")" "$@"
}

# The guard's limits for a container: Docker starts it outside the guard's control group.
#   docker run --rm $(docker_limits) IMAGE
docker_limits() {
  [ -n "${BRAGNAN_GUARD_CPUS:-}" ] || return 0
  [ "${BRAGNAN_GUARD_MEMORY_MB:-0}" = 0 ] || printf -- '--memory=%sm --memory-swap=%sm ' "$BRAGNAN_GUARD_MEMORY_MB" "$BRAGNAN_GUARD_MEMORY_MB"
  printf -- '--cpus=%s --cpu-shares=256' "$BRAGNAN_GUARD_CPUS"
}

# Prints the host cargo when native builds are possible (a C toolchain and cargo, from PATH or
# ~/.cargo/bin); prints nothing otherwise, and callers fall back to scripts/cargo-docker.sh.
host_cargo() {
  command -v cc >/dev/null 2>&1 || return 0
  if command -v cargo >/dev/null 2>&1; then
    command -v cargo
  elif [ -x "$HOME/.cargo/bin/cargo" ]; then
    echo "$HOME/.cargo/bin/cargo"
  fi
}
