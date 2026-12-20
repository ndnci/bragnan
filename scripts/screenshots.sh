#!/usr/bin/env bash
# Screenshots of the real product for the README and the documentation, in light and dark:
# a fresh database, the API and the worker in demo mode (the offline model, fictional data), the
# production web build, then apps/web/screenshots/ in the official Playwright image. The pictures
# are written to docs/public/screenshots/, and the static demo's recording (ADR-0047) to
# apps/web/screenshots/.results/demo-data.json. Everything else is removed at exit.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
under_guard -- "$@"
cd "$BRAGNAN_ROOT"
load_env
PW_VERSION="$(node -p "require('./apps/web/package.json').devDependencies['@playwright/test']")"
DB="bragnan_shots_$(date +%s)"
API_PORT=18180
WEB_PORT=13100
LOG_DIR="$(mktemp -d)"
web_pid=""
worker_pid=""
api_pid=""
cleanup() {
  [ -n "$web_pid" ] && kill -- "-$web_pid" 2>/dev/null || true
  [ -n "$worker_pid" ] && kill "$worker_pid" 2>/dev/null || true
  [ -n "$api_pid" ] && kill "$api_pid" 2>/dev/null || true
  docker stop bragnan-shots-api bragnan-shots-worker >/dev/null 2>&1 || true
  compose_dev exec -T postgres dropdb -U postgres --if-exists "$DB" >/dev/null 2>&1 || true
  echo "logs: $LOG_DIR"
}
trap cleanup EXIT

for port in $API_PORT $WEB_PORT; do
  if (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null; then die "port $port is already in use"; fi
done

compose_dev exec -T postgres createdb -U postgres -O bragnan_owner "$DB"
export DATABASE_URL="${DATABASE_URL%/*}/$DB"
export BRAGNAN_MODE=demo BRAGNAN_PUBLIC_URL="http://localhost:$WEB_PORT" BRAGNAN_BIND_ADDR="127.0.0.1:$API_PORT"
export BRAGNAN_STORAGE_DIR="$LOG_DIR/objects"

HOST_CARGO="$(host_cargo)"
if [ -n "$HOST_CARGO" ]; then
  "$HOST_CARGO" build -q -p bragnan-api -p bragnan-worker
  target/debug/bragnan-api >"$LOG_DIR/api.log" 2>&1 &
  api_pid=$!
else
  scripts/cargo-docker.sh build -q -p bragnan-api -p bragnan-worker
  BRAGNAN_DOCKER_NAME=bragnan-shots-api scripts/cargo-docker.sh run -q -p bragnan-api >"$LOG_DIR/api.log" 2>&1 &
fi
for _ in $(seq 1 120); do curl -sf "localhost:$API_PORT/readyz" >/dev/null && break; sleep 1; done
curl -sf "localhost:$API_PORT/readyz" >/dev/null || die "API did not start (see $LOG_DIR/api.log)"
if [ -n "$HOST_CARGO" ]; then
  target/debug/bragnan-worker >"$LOG_DIR/worker.log" 2>&1 &
else
  BRAGNAN_DOCKER_NAME=bragnan-shots-worker scripts/cargo-docker.sh run -q -p bragnan-worker >"$LOG_DIR/worker.log" 2>&1 &
fi
worker_pid=$!
SETUP_TOKEN="$(grep -o 'token=bgb_[A-Za-z0-9_-]*' "$LOG_DIR/api.log" | head -1 | cut -d= -f2)"
[ -n "$SETUP_TOKEN" ] || die "no setup token in API output"

(cd apps/web && NEXT_TELEMETRY_DISABLED=1 BRAGNAN_API_URL="http://127.0.0.1:$API_PORT" pnpm build >"$LOG_DIR/build.log" 2>&1) || die "web build failed"
(cd apps/web && BRAGNAN_API_URL="http://127.0.0.1:$API_PORT" PORT=$WEB_PORT exec setsid pnpm exec next start -p $WEB_PORT >"$LOG_DIR/web.log" 2>&1) &
web_pid=$!
for _ in $(seq 1 60); do curl -sf -o /dev/null "localhost:$WEB_PORT/login" && break; sleep 1; done

# shellcheck disable=SC2046 # several flags
docker run --rm $(docker_limits) --network host --ipc=host --user "$(id -u):$(id -g)" \
  -e HOME=/tmp -e BASE_URL="http://localhost:$WEB_PORT" -e SETUP_TOKEN="$SETUP_TOKEN" -e CI=1 \
  -e DEMO_DATA=/work/apps/web/screenshots/.results/demo-data.json \
  -v "$BRAGNAN_ROOT":/work -w /work/apps/web \
  "mcr.microsoft.com/playwright:v${PW_VERSION}-noble" \
  node node_modules/@playwright/test/cli.js test --config playwright.screenshots.config.ts "$@"
c_ok "screenshots written to docs/public/screenshots/"
