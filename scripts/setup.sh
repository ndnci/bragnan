#!/usr/bin/env bash
# Prepares a development checkout. Idempotent and non-destructive: existing files are never overwritten.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"

echo "Checking prerequisites"
have docker && c_ok "docker $(docker --version | awk '{print $3}' | tr -d ,)" || die "Docker is required (https://docs.docker.com/engine/install/)"
docker compose version >/dev/null 2>&1 && c_ok "docker compose" || die "Docker Compose v2 is required"
if have cc; then c_ok "C toolchain (native cargo builds)"; else c_warn "no C compiler: cargo will run inside the official Rust image (install build-essential for native builds)"; fi
have node && c_ok "node $(node --version)" || c_warn "node not found on PATH (needed for the web app; Node 24 LTS recommended)"
have pnpm && c_ok "pnpm $(pnpm --version)" || c_warn "pnpm not found (corepack enable or npm i -g pnpm@10)"

echo "Configuring environment"
if [ -f .env ]; then
  c_ok ".env exists (left untouched)"
else
  owner_pw="$(rand_secret 24)"
  sed -e "s|^POSTGRES_SUPERUSER_PASSWORD=.*|POSTGRES_SUPERUSER_PASSWORD=$(rand_secret 24)|" \
      -e "s|^BRAGNAN_DB_OWNER_PASSWORD=.*|BRAGNAN_DB_OWNER_PASSWORD=${owner_pw}|" \
      -e "s|CHANGE_ME|${owner_pw}|" .env.example > .env
  chmod 600 .env
  c_ok ".env created with random secrets (mode 600)"
fi

key_file="$(grep -E '^BRAGNAN_MASTER_KEY_FILE=' .env | cut -d= -f2-)"
key_file="${key_file:-./data/secrets/master.key}"
if [ -f "$key_file" ]; then
  c_ok "vault master key present ($key_file)"
else
  mkdir -p "$(dirname "$key_file")"
  chmod 700 "$(dirname "$key_file")"
  (umask 077; head -c 32 /dev/urandom | base64 > "$key_file")
  c_ok "vault master key generated at $key_file — back it up separately, it is not stored in the database"
fi
mkdir -p data/objects

if [ -f package.json ] && have pnpm; then
  echo "Installing JS dependencies"
  pnpm install --frozen-lockfile 2>/dev/null || pnpm install
fi
echo "Done. Next: 'make up' then 'make dev' (offline model; 'make dev-vm' for real models, in a VM)."
