#!/usr/bin/env bash
# End-to-end tests: fresh database + API (:18080) + production web build (:13000) + Playwright.
# Playwright runs in its official image so no browser or system library is installed on the host.
# Everything created here is removed at exit (database dropped, processes stopped).
# The whole story is told, or one of its three parts with E2E_PART=1, 2 or 3, as the runners of CI do
# (apps/web/e2e/parts.ts).
set -euo pipefail
. "$(dirname "$0")/lib.sh"
under_guard -- "$@"
cd "$BRAGNAN_ROOT"
load_env
PW_VERSION="$(node -p "require('./apps/web/package.json').devDependencies['@playwright/test']")"
DB="bragnan_e2e_$(date +%s)"
API_PORT=18080
WEB_PORT=13000
IDP_PORT=18090
TELEGRAM_PORT=18091
MCP_OAUTH_PORT=18092
SANDBOX_PORT=18093
SITE_PORT=18094
MODELS_PORT=18095
MANAGER_PORT=18096
SUBSCRIPTIONS_PORT=18097
CALENDAR_PORT=18098
WEBDAV_PORT=18100
RELAYNEST_PORT=18101
LOCAL_MODELS_PORT=18102
LOG_DIR="$(mktemp -d)"
web_pid=""
idp_pid=""
telegram_pid=""
mcp_oauth_pid=""
catalog_pid=""
subscriptions_pid=""
sandbox_pid=""
site_pid=""
models_pid=""
manager_pid=""
calendar_pid=""
webdav_pid=""
relaynest_pid=""
local_models_pid=""
worker_pid=""
api_pid=""
cleanup() {
  # The web server runs in its own process group (setsid): stop the whole group, not just pnpm.
  [ -n "$web_pid" ] && kill -- "-$web_pid" 2>/dev/null || true
  [ -n "$worker_pid" ] && kill "$worker_pid" 2>/dev/null || true
  [ -n "$idp_pid" ] && kill "$idp_pid" 2>/dev/null || true
  [ -n "$telegram_pid" ] && kill "$telegram_pid" 2>/dev/null || true
  [ -n "$mcp_oauth_pid" ] && kill "$mcp_oauth_pid" 2>/dev/null || true
  [ -n "$catalog_pid" ] && kill "$catalog_pid" 2>/dev/null || true
  [ -n "$subscriptions_pid" ] && kill "$subscriptions_pid" 2>/dev/null || true
  # The controller closes its sessions (containers) as it stops: wait for it.
  [ -n "$sandbox_pid" ] && { kill "$sandbox_pid" 2>/dev/null; wait "$sandbox_pid" 2>/dev/null; } || true
  [ -n "$site_pid" ] && kill "$site_pid" 2>/dev/null || true
  [ -n "$models_pid" ] && kill "$models_pid" 2>/dev/null || true
  [ -n "$manager_pid" ] && kill "$manager_pid" 2>/dev/null || true
  [ -n "$calendar_pid" ] && kill "$calendar_pid" 2>/dev/null || true
  [ -n "$webdav_pid" ] && kill "$webdav_pid" 2>/dev/null || true
  [ -n "$relaynest_pid" ] && kill "$relaynest_pid" 2>/dev/null || true
  [ -n "$local_models_pid" ] && kill "$local_models_pid" 2>/dev/null || true
  [ -n "$api_pid" ] && kill "$api_pid" 2>/dev/null || true
  docker stop bragnan-e2e-api bragnan-e2e-worker >/dev/null 2>&1 || true
  compose_dev exec -T postgres dropdb -U postgres --if-exists "$DB" >/dev/null 2>&1 || true
  echo "logs: $LOG_DIR"
}
trap cleanup EXIT

# How long each part before the first test took, in the output: what to look at when a run is slow.
part_started=$SECONDS
took() {
  c_info "$1: $((SECONDS - part_started)) s"
  part_started=$SECONDS
}

for port in $API_PORT $WEB_PORT $IDP_PORT $TELEGRAM_PORT $MCP_OAUTH_PORT $SANDBOX_PORT $SITE_PORT $MODELS_PORT $MANAGER_PORT $SUBSCRIPTIONS_PORT $CALENDAR_PORT $WEBDAV_PORT $RELAYNEST_PORT $LOCAL_MODELS_PORT; do
  if (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null; then die "port $port is already in use (leftover e2e run?)"; fi
done

compose_dev exec -T postgres createdb -U postgres -O bragnan_owner "$DB"
export DATABASE_URL="${DATABASE_URL%/*}/$DB"
# Off on a new instance (ADR-0238), and part of the story.
export BRAGNAN_FEATURE_CUSTOM_ROLES=on BRAGNAN_FEATURE_TRAINING=on BRAGNAN_FEATURE_GITHUB=on
export BRAGNAN_FEATURE_WAYS_OUT=on BRAGNAN_FEATURE_LOCAL_MODELS=on BRAGNAN_FEATURE_SCIENCE_KITS=on BRAGNAN_FEATURE_SINGLE_SIGN_ON=on
export BRAGNAN_MODE=test BRAGNAN_PUBLIC_URL="http://localhost:$WEB_PORT" BRAGNAN_BIND_ADDR="127.0.0.1:$API_PORT"
# A test-only sign-in provider (apps/web/e2e/fake-oidc.mjs) for the single sign-on story.
PORT=$IDP_PORT CLIENT_ID=bragnan-e2e CLIENT_SECRET=e2e-secret node apps/web/e2e/fake-oidc.mjs >"$LOG_DIR/idp.log" 2>&1 &
idp_pid=$!
export BRAGNAN_OIDC_ISSUER="http://127.0.0.1:$IDP_PORT" BRAGNAN_OIDC_CLIENT_ID=bragnan-e2e \
  BRAGNAN_OIDC_CLIENT_SECRET=e2e-secret BRAGNAN_OIDC_NAME="Test ID"
# It also answers for Dropbox, which the settings story sets up in the app.
export BRAGNAN_OAUTH_DROPBOX_TOKEN_URL="http://127.0.0.1:$IDP_PORT/token"
# A test-only Telegram Bot API (apps/web/e2e/fake-telegram.mjs) for the chat apps story; the
# worker asks it for updates (long polling), as with a bot behind NAT.
PORT=$TELEGRAM_PORT TOKEN=4242:e2e-bot-token node apps/web/e2e/fake-telegram.mjs >"$LOG_DIR/telegram.log" 2>&1 &
telegram_pid=$!
export BRAGNAN_TELEGRAM_BOT_TOKEN=4242:e2e-bot-token BRAGNAN_TELEGRAM_API_URL="http://127.0.0.1:$TELEGRAM_PORT"
# Uploaded files of this run stay with its logs, away from the development data.
export BRAGNAN_STORAGE_DIR="$LOG_DIR/objects"
# The development stack's test mail server (GreenMail) is on this machine: allowed without TLS.
MAIL_API_PORT="${BRAGNAN_TEST_MAIL_API_PORT:-53080}"
export BRAGNAN_MAIL_PRIVATE_HOSTS="127.0.0.1:${BRAGNAN_TEST_IMAP_PORT:-53143},127.0.0.1:${BRAGNAN_TEST_SMTP_PORT:-53025}"
# The example apps are unsigned: allowed on this test instance only.
export BRAGNAN_APPS_ALLOW_UNSIGNED=true
# The MCP story connects Bragnan to its own MCP endpoint on the loopback, and to a test-only MCP
# server that asks for a sign-in (apps/web/e2e/fake-mcp-oauth.mjs, with its authorization server).
PORT=$MCP_OAUTH_PORT node apps/web/e2e/fake-mcp-oauth.mjs >"$LOG_DIR/mcp-oauth.log" 2>&1 &
mcp_oauth_pid=$!
export BRAGNAN_MCP_PRIVATE="http://127.0.0.1:$API_PORT,http://127.0.0.1:$MCP_OAUTH_PORT"
# A test-only model host (apps/web/e2e/fake-models.mjs) and the catalog that points at it, for the
# memory search story: the worker installs a tiny model from it with the button.
mkdir -p apps/web/e2e/.results
PORT=$MODELS_PORT CATALOG=apps/web/e2e/.results/embedding-models.json node apps/web/e2e/fake-models.mjs >"$LOG_DIR/models.log" 2>&1 &
models_pid=$!
for _ in $(seq 1 20); do [ -s apps/web/e2e/.results/embedding-models.json ] && break; sleep 0.2; done
export BRAGNAN_TEST_EMBEDDING_CATALOG="$BRAGNAN_ROOT/apps/web/e2e/.results/embedding-models.json"
# A test-only manager (apps/web/e2e/fake-manager.mjs) for the server story: it answers like the
# real one, behind its token, and runs nothing.
BRAGNAN_MANAGER_TOKEN="$(rand_secret 32)"
PORT=$MANAGER_PORT TOKEN="$BRAGNAN_MANAGER_TOKEN" node apps/web/e2e/fake-manager.mjs >"$LOG_DIR/manager.log" 2>&1 &
manager_pid=$!
export BRAGNAN_MANAGER_URL="http://127.0.0.1:$MANAGER_PORT" BRAGNAN_MANAGER_TOKEN
# The subscriptions story signs in to a stand-in of OpenAI and OpenRouter
# (apps/web/e2e/fake-subscriptions.mjs); the configuration refuses moving them in production.
PORT=$SUBSCRIPTIONS_PORT node apps/web/e2e/fake-subscriptions.mjs >"$LOG_DIR/subscriptions.log" 2>&1 &
subscriptions_pid=$!
export BRAGNAN_CHATGPT_ISSUER="http://127.0.0.1:$SUBSCRIPTIONS_PORT" \
  BRAGNAN_CHATGPT_API_URL="http://127.0.0.1:$SUBSCRIPTIONS_PORT/v1" \
  BRAGNAN_OPENROUTER_URL="http://127.0.0.1:$SUBSCRIPTIONS_PORT"
# A test-only CalDAV server and ICS feed (apps/web/e2e/fake-calendar.mjs) for the calendar story.
PORT=$CALENDAR_PORT node apps/web/e2e/fake-calendar.mjs >"$LOG_DIR/calendar.log" 2>&1 &
calendar_pid=$!
export BRAGNAN_CALENDAR_PRIVATE="http://127.0.0.1:$CALENDAR_PORT"
# The drives story connects a test-only WebDAV server (apps/web/e2e/fake-webdav.mjs) on the
# loopback: the administrator allows its private address in the form.
PORT=$WEBDAV_PORT PASSWORD=drive-pass node apps/web/e2e/fake-webdav.mjs >"$LOG_DIR/webdav.log" 2>&1 &
webdav_pid=$!
# A test-only Relaynest with its DNS over HTTPS resolver (apps/web/e2e/fake-relaynest.mjs) for the
# addresses story (ADR-0074): it answers like Relaynest's API, sends nothing and publishes the
# domain's records itself.
BRAGNAN_RELAYNEST_TOKEN="$(node -e 'const c=require("crypto"),a="ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",r=(n)=>Array.from(c.randomBytes(n),(b)=>a[b%62]).join("");console.log(`rn_${r(10)}_${r(40)}`)')"
PORT=$RELAYNEST_PORT TOKEN="$BRAGNAN_RELAYNEST_TOKEN" node apps/web/e2e/fake-relaynest.mjs >"$LOG_DIR/relaynest.log" 2>&1 &
relaynest_pid=$!
export BRAGNAN_RELAYNEST_URL="http://127.0.0.1:$RELAYNEST_PORT" BRAGNAN_RELAYNEST_TOKEN \
  BRAGNAN_DNS_JSON_URL="http://127.0.0.1:$RELAYNEST_PORT/dns-query"
# A test-only LocalAI (apps/web/e2e/fake-localai.mjs) for the local models story (ADR-0087): it
# answers like the real one, behind its token, and downloads and runs nothing.
BRAGNAN_LOCAL_MODELS_TOKEN="$(rand_secret 32)"
PORT=$LOCAL_MODELS_PORT TOKEN="$BRAGNAN_LOCAL_MODELS_TOKEN" SLOW=sd-1.5-ggml node apps/web/e2e/fake-localai.mjs >"$LOG_DIR/local-models.log" 2>&1 &
local_models_pid=$!
export BRAGNAN_LOCAL_MODELS_URL="http://127.0.0.1:$LOCAL_MODELS_PORT" BRAGNAN_LOCAL_MODELS_TOKEN \
  BRAGNAN_LOCAL_MODELS_MEMORY=8g
APP_PACKAGE=""
REGISTRY_PACKAGE=""
if [ -n "$(host_cargo)" ] && rustup target list --installed 2>/dev/null | grep -q wasm32-unknown-unknown; then
  scripts/build-example-apps.sh >"$LOG_DIR/apps.log" 2>&1 && APP_PACKAGE=/work/examples/apps/dist/habits.bragnan
  # A local app catalog (ADR-0065, test-only `fake_registry` example) lists a signed Habits 1.2.0:
  # the installed 1.1.0 is updated from it, and drafts are published to it.
  if [ -n "$APP_PACKAGE" ]; then
    bragnan_cli() { "$(host_cargo)" run -q -p bragnan-cli --bin bragnan -- "$@"; }
    mkdir -p "$LOG_DIR/keys" "$LOG_DIR/catalog"
    bragnan_cli app keygen --out "$LOG_DIR/keys/publisher.key" >/dev/null
    rm -rf "$LOG_DIR/habits-next" && cp -r examples/apps/habits/app "$LOG_DIR/habits-next"
    node -e 'const f=process.argv[1],m=JSON.parse(require("fs").readFileSync(f));m.version="1.2.0";m.homepage="https://example.org/habits";require("fs").writeFileSync(f,JSON.stringify(m,null,2))' \
      "$LOG_DIR/habits-next/manifest.json"
    bragnan_cli app package "$LOG_DIR/habits-next" --key "$LOG_DIR/keys/publisher.key" \
      --out examples/apps/dist/habits-next.bragnan >>"$LOG_DIR/apps.log"
    cp examples/apps/dist/habits-next.bragnan "$LOG_DIR/catalog/"
    # A skill somebody else published (ADR-0088).
    bragnan_cli app package apps/web/e2e/skill --key "$LOG_DIR/keys/publisher.key" \
      --out "$LOG_DIR/catalog/plants.bragnan" >>"$LOG_DIR/apps.log"
    REGISTRY_PACKAGE=/work/examples/apps/dist/habits-next.bragnan
    "$(host_cargo)" build -q -p bragnan-apps --features fake-registry --example fake_registry
    target/debug/examples/fake_registry "$LOG_DIR/catalog" >"$LOG_DIR/catalog.log" 2>&1 &
    catalog_pid=$!
    for _ in $(seq 50); do grep -q PUBLIC_KEY "$LOG_DIR/catalog.log" && break; sleep 0.2; done
    export BRAGNAN_APP_REGISTRY_URL="$(sed -n 's/^BRAGNAN_APP_REGISTRY_URL=//p' "$LOG_DIR/catalog.log")"
    export BRAGNAN_APP_REGISTRY_PUBLIC_KEY="$(sed -n 's/^BRAGNAN_APP_REGISTRY_PUBLIC_KEY=//p' "$LOG_DIR/catalog.log")"
  fi
fi
took "example apps, the bragnan command and the app catalog"

# The API serves HTTP and applies migrations; the worker executes agent runs and background jobs.
HOST_CARGO="$(host_cargo)"
SANDBOX=""
if [ -n "$HOST_CARGO" ]; then
  "$HOST_CARGO" build -q -p bragnan-api -p bragnan-worker -p bragnan-sandbox
  took "API, worker and sandbox controller"
  # The code sandbox controller on the loopback (X-003), for the MCP program story: it starts
  # containers from the runtime image, built here when it is missing.
  SANDBOX_IMAGE="${BRAGNAN_TEST_SANDBOX_IMAGE:-bragnan-sandbox-runtime:dev}"
  docker image inspect "$SANDBOX_IMAGE" >/dev/null 2>&1 ||
    docker build -q -f deploy/docker/sandbox-runtime.Dockerfile -t "$SANDBOX_IMAGE" . >"$LOG_DIR/sandbox-image.log" 2>&1
  # The browser story (BR-001/BR-002): Chromium in the sandbox reaches a test-only site
  # (apps/web/e2e/fake-site.mjs) on this machine through the egress proxy, run on the host here.
  BROWSER_IMAGE="${BRAGNAN_TEST_BROWSER_IMAGE:-bragnan-sandbox-browser:dev}"
  docker image inspect "$BROWSER_IMAGE" >/dev/null 2>&1 ||
    docker build -q -f deploy/docker/sandbox-browser.Dockerfile -t "$BROWSER_IMAGE" . >"$LOG_DIR/browser-image.log" 2>&1
  # The app drafts story (PL-007): apps the assistant writes are compiled and tested offline in
  # the build image.
  BUILD_IMAGE="${BRAGNAN_TEST_BUILD_IMAGE:-bragnan-sandbox-build:dev}"
  docker image inspect "$BUILD_IMAGE" >/dev/null 2>&1 ||
    docker build -q -f deploy/docker/sandbox-build.Dockerfile -t "$BUILD_IMAGE" . >"$LOG_DIR/build-image.log" 2>&1
  PORT=$SITE_PORT node apps/web/e2e/fake-site.mjs >"$LOG_DIR/site.log" 2>&1 &
  site_pid=$!
  BRAGNAN_SANDBOX_TOKEN="$(head -c 32 /dev/urandom | base64 | tr -d '/+=')"
  BRAGNAN_SANDBOX_TOKEN="$BRAGNAN_SANDBOX_TOKEN" BRAGNAN_SANDBOX_IMAGE="$SANDBOX_IMAGE" \
    BRAGNAN_SANDBOX_BROWSER_IMAGE="$BROWSER_IMAGE" BRAGNAN_SANDBOX_BUILD_IMAGE="$BUILD_IMAGE" \
    BRAGNAN_SANDBOX_EGRESS_PRIVATE="localhost:$SITE_PORT" \
    BRAGNAN_SANDBOX_PROXY_ON_HOST=true BRAGNAN_SANDBOX_RUNTIME=auto \
    BRAGNAN_SANDBOX_BIND="127.0.0.1:$SANDBOX_PORT" target/debug/bragnan-sandbox >"$LOG_DIR/sandbox.log" 2>&1 &
  sandbox_pid=$!
  export BRAGNAN_SANDBOX_URL="http://127.0.0.1:$SANDBOX_PORT" BRAGNAN_SANDBOX_TOKEN \
    BRAGNAN_SANDBOX_INTERNET=true BRAGNAN_SANDBOX_BROWSER=true BRAGNAN_SANDBOX_APP_BUILDS=true
  SANDBOX=1
  # Run the binaries directly so the cleanup stops the real processes.
  target/debug/bragnan-api >"$LOG_DIR/api.log" 2>&1 &
  api_pid=$!
else
  scripts/cargo-docker.sh build -q -p bragnan-api -p bragnan-worker
  # The same catalog, where the container sees the repository.
  export BRAGNAN_TEST_EMBEDDING_CATALOG=/work/apps/web/e2e/.results/embedding-models.json
  BRAGNAN_DOCKER_NAME=bragnan-e2e-api scripts/cargo-docker.sh run -q -p bragnan-api >"$LOG_DIR/api.log" 2>&1 &
fi
for _ in $(seq 1 120); do curl -sf "localhost:$API_PORT/readyz" >/dev/null && break; sleep 1; done
curl -sf "localhost:$API_PORT/readyz" >/dev/null || die "API did not start (see $LOG_DIR/api.log)"
if [ -n "$HOST_CARGO" ]; then
  target/debug/bragnan-worker >"$LOG_DIR/worker.log" 2>&1 &
else
  BRAGNAN_DOCKER_NAME=bragnan-e2e-worker scripts/cargo-docker.sh run -q -p bragnan-worker >"$LOG_DIR/worker.log" 2>&1 &
fi
worker_pid=$!
SETUP_TOKEN="$(grep -o 'token=bgb_[A-Za-z0-9_-]*' "$LOG_DIR/api.log" | head -1 | cut -d= -f2)"
[ -n "$SETUP_TOKEN" ] || die "no setup token in API output"
took "sandbox images, and the servers started"

(cd apps/web && NEXT_TELEMETRY_DISABLED=1 BRAGNAN_API_URL="http://127.0.0.1:$API_PORT" pnpm build >"$LOG_DIR/build.log" 2>&1) || die "web build failed"
(cd apps/web && BRAGNAN_API_URL="http://127.0.0.1:$API_PORT" PORT=$WEB_PORT exec setsid pnpm exec next start -p $WEB_PORT >"$LOG_DIR/web.log" 2>&1) &
web_pid=$!
for _ in $(seq 1 60); do curl -sf -o /dev/null "localhost:$WEB_PORT/login" && break; sleep 1; done
took "web app built and started"

# The browser extension (EX-001), built for this run: it may reach the plain-HTTP test instance
# and the story's local page without asking (development builds only).
EXTENSION_DIR=""
if (cd apps/extension && WXT_BRAGNAN_ALLOW_HTTP=true WXT_BRAGNAN_HOSTS="http://localhost/* http://127.0.0.1/*" \
  WXT_OUT_DIR=.output/e2e pnpm exec wxt build >"$LOG_DIR/extension.log" 2>&1); then
  EXTENSION_DIR=/work/apps/extension/.output/e2e/chrome-mv3
fi
took "browser extension"

# shellcheck disable=SC2046 # several flags
docker run --rm $(docker_limits) --network host --ipc=host --user "$(id -u):$(id -g)" \
  -e HOME=/tmp -e BASE_URL="http://localhost:$WEB_PORT" -e SETUP_TOKEN="$SETUP_TOKEN" -e APP_PACKAGE="$APP_PACKAGE" -e REGISTRY_PACKAGE="$REGISTRY_PACKAGE" -e MAIL_API_PORT="$MAIL_API_PORT" -e TELEGRAM_PORT="$TELEGRAM_PORT" -e API_PORT="$API_PORT" -e MCP_OAUTH_PORT="$MCP_OAUTH_PORT" -e SANDBOX="$SANDBOX" -e SITE_PORT="$SITE_PORT" -e RELAYNEST_PORT="$RELAYNEST_PORT" -e CALENDAR_PORT="$CALENDAR_PORT" -e EXTENSION_DIR="$EXTENSION_DIR" \
  -e HOME=/tmp -e BASE_URL="http://localhost:$WEB_PORT" -e SETUP_TOKEN="$SETUP_TOKEN" -e APP_PACKAGE="$APP_PACKAGE" -e REGISTRY_PACKAGE="$REGISTRY_PACKAGE" -e MAIL_API_PORT="$MAIL_API_PORT" -e TELEGRAM_PORT="$TELEGRAM_PORT" -e API_PORT="$API_PORT" -e MCP_OAUTH_PORT="$MCP_OAUTH_PORT" -e SANDBOX="$SANDBOX" -e SITE_PORT="$SITE_PORT" -e RELAYNEST_PORT="$RELAYNEST_PORT" -e WEBDAV_PORT="$WEBDAV_PORT" -e EXTENSION_DIR="$EXTENSION_DIR" \
  -e MAIL_IMAP_PORT="${BRAGNAN_TEST_IMAP_PORT:-53143}" -e MAIL_SMTP_PORT="${BRAGNAN_TEST_SMTP_PORT:-53025}" -e CI=1 \
  -e E2E_PART="${E2E_PART:-}" \
  -v "$BRAGNAN_ROOT":/work -w /work/apps/web \
  "mcr.microsoft.com/playwright:v${PW_VERSION}-noble" \
  node node_modules/@playwright/test/cli.js test "$@"
