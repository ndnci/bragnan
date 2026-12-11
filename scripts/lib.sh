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
