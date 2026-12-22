#!/usr/bin/env bash
# Read-only diagnostics for a development or self-hosted checkout.
set -uo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"
problems=0
fail() { c_err "$*"; problems=$((problems + 1)); }

echo "Tools"
have docker && c_ok "docker $(docker --version | awk '{print $3}' | tr -d ,)" || fail "docker missing"
docker info >/dev/null 2>&1 && c_ok "docker daemon reachable" || fail "docker daemon not reachable"
have cc && c_ok "C toolchain present (native cargo)" || c_warn "no C toolchain: cargo runs in Docker (slower first build)"
have cargo || [ -x "$HOME/.cargo/bin/cargo" ] && c_ok "rustup/cargo installed" || c_warn "cargo not installed natively"
have sccache && c_ok "sccache available (export RUSTC_WRAPPER=sccache)" || c_warn "sccache not installed (optional, speeds up rebuilds)"
have mold && c_ok "mold available (faster linking)" || c_warn "mold not installed (optional)"
have node && c_ok "node $(node --version)" || c_warn "node not on PATH"
have pnpm && c_ok "pnpm $(pnpm --version)" || c_warn "pnpm not on PATH"

echo "Configuration"
if [ -f .env ]; then
  perms=$(stat -c %a .env 2>/dev/null || echo "?")
  [ "$perms" = "600" ] && c_ok ".env present (mode 600)" || c_warn ".env mode is $perms (recommended 600)"
  load_env
  [ -f "${BRAGNAN_MASTER_KEY_FILE:-./data/secrets/master.key}" ] && c_ok "vault master key file present" || fail "vault master key missing (run make setup)"
  case "${BRAGNAN_MODE:-production}" in production|development|demo|test) c_ok "mode ${BRAGNAN_MODE:-production}";; *) fail "invalid BRAGNAN_MODE";; esac
else
  fail ".env missing (run make setup)"
fi

echo "Infrastructure"
if compose_dev ps --status running --services 2>/dev/null | grep -q postgres; then
  compose_dev exec -T postgres pg_isready -U postgres -d bragnan >/dev/null 2>&1 && c_ok "PostgreSQL ready" || fail "PostgreSQL not ready"
  compose_dev exec -T postgres psql -U postgres -d bragnan -Atc "SELECT extversion FROM pg_extension WHERE extname='vector'" 2>/dev/null | grep -q . \
    && c_ok "pgvector installed" || fail "pgvector extension missing in database bragnan"
else
  c_warn "dev PostgreSQL not running (make up)"
fi
for port in "${BRAGNAN_DB_PORT:-55432}" 8080 3000; do
  if (exec 3<>/dev/tcp/127.0.0.1/"$port") 2>/dev/null; then c_ok "port $port in use (expected if services run)"; else c_warn "port $port free"; fi
done

echo "Dev VM (real models in development, ADR-0037)"
if [ -f /etc/bragnan/dev-vm ]; then
  c_ok "running inside the dev VM: real models allowed in development"
else
  c_info "on this computer: make dev uses the offline model; make dev-vm runs real models in the VM"
  . deploy/vm/lima.lock
  if [ -x ".tools/lima/$LIMA_VERSION/bin/limactl" ]; then c_ok "Lima $LIMA_VERSION downloaded (make vm-status)"; else c_info "Lima is downloaded on the first make dev-vm or make try"; fi
fi

echo "Phone app (docs/operations/mobile.md, optional)"
scripts/mobile.sh status

echo "Memory and processors (AGENTS.md, Memory and processors)"
while read -r line; do c_info "$line"; done < <(scripts/guard.sh status)

echo "Disk (AGENTS.md, Disk space)"
df_free=$(df -Pk . | awk 'NR==2 {print int($4/1024/1024)}')
if [ "${df_free:-0}" -ge 20 ]; then c_ok "disk: ${df_free} GiB free"
elif [ "${df_free:-0}" -ge 5 ]; then c_warn "disk: ${df_free} GiB free (under 20: make test-db-clean, make prune-build APPLY=1)"
else fail "disk: only ${df_free} GiB free (make test-db-clean, make prune-build APPLY=1)"; fi
if [ -d target ]; then
  target_gib=$(du -sk target 2>/dev/null | awk '{print int($1/1024/1024)}')
  if [ "${target_gib:-0}" -lt 40 ]; then c_ok "target/: ${target_gib} GiB"; else c_warn "target/: ${target_gib} GiB (make prune-build APPLY=1)"; fi
fi
# A build kept in a Docker volume is out of sight: nothing in this repository creates one.
hidden=$(docker system df -v 2>/dev/null | awk '/^VOLUME NAME/ {v=1; next} v && NF==0 {v=0} v && $1 ~ /(target|cargo-build|rust-build)/ {print $1 " (" $3 ")"}')
if [ -n "$hidden" ]; then
  while read -r line; do c_warn "Docker volume with build output: $line (docker volume rm, once nothing uses it)"; done <<<"$hidden"
else
  c_ok "no Docker volume holds build output"
fi
if grep -qx postgres <<<"$(compose_dev ps --status running --services 2>/dev/null)"; then
  read -r test_dbs test_mib < <(compose_dev exec -T postgres psql -U postgres -At -F ' ' -c \
    "SELECT count(*), (coalesce(sum(pg_database_size(datname)), 0) / 1048576)::bigint FROM pg_database WHERE datname ~ '^bragnan_(test|eval)_'" 2>/dev/null)
  if [ "${test_dbs:-0}" -le 300 ]; then c_ok "test databases: ${test_dbs:-0} (${test_mib:-0} MiB)"
  else c_warn "test databases: ${test_dbs} (${test_mib} MiB): make test-db-clean"; fi
fi

echo
[ "$problems" -eq 0 ] && echo "No blocking problem found." || { echo "$problems problem(s) found."; exit 1; }
