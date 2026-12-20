#!/usr/bin/env bash
# Runs API, worker and web app together. Ctrl-C stops these processes (infrastructure keeps running).
#
# The API and the worker are built first, in this terminal. Then the three processes write to
# target/dev-logs/{api,worker,web}.log (`make dev-logs` follows them) while this terminal shows
# only their warnings and errors, and a summary once everything answers: the web app's address
# and, while the instance has no administrator, its one-time setup link. LOGS=1 shows every line.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
# It runs for hours: it has the same limits, but does not take the turn of a build.
under_guard --alongside -- "$@"
cd "$BRAGNAN_ROOT"
load_env
IN_VM=0
[ -f /etc/bragnan/dev-vm ] && IN_VM=1
# Real models and the code sandbox run only in the dev VM (ADR-0037). On this computer the
# offline model of demo mode answers instead; `make dev-vm` runs this same loop in the VM.
if [ "$IN_VM" = 0 ] && [ "${BRAGNAN_MODE:-development}" != test ]; then
  export BRAGNAN_MODE=demo
  unset BRAGNAN_SANDBOX_URL
  c_info "on this computer: demo mode with the offline model; real models run in the dev VM (make dev-vm)"
fi
CARGO="${CARGO:-$(host_cargo)}"
CARGO="${CARGO:-scripts/cargo-docker.sh}"

LOG_DIR="$BRAGNAN_ROOT/target/dev-logs"
WEB_URL="${BRAGNAN_PUBLIC_URL:-http://localhost:3000}"
WEB_LOCAL=http://127.0.0.1:3000 # the port of apps/web's dev script
API_LOCAL="http://${BRAGNAN_BIND_ADDR:-127.0.0.1:8080}"
API_LOCAL="${API_LOCAL/0.0.0.0/127.0.0.1}"
# Lines shown in this terminal; every line goes to the log files.
SHOW_RUST='^[0-9][0-9T:.Z-]* +(WARN|ERROR) |panicked|^Error'
SHOW_WEB='⨯|⚠|Error|error'
if [ "${LOGS:-0}" = 1 ]; then
  SHOW_RUST=''
  SHOW_WEB=''
fi
mkdir -p "$LOG_DIR"
# Private (0700), removed at exit: the setup link waits here, out of the log files.
RUN_DIR="$(mktemp -d)"

names=()
pids=()
# shellcheck disable=SC2329 # run by the EXIT trap below
cleanup() {
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
  wait 2>/dev/null || true
  rm -rf "$RUN_DIR"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

step() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }

# Copies a process's output, without colors, into its log file, and shows the lines matching
# the pattern in this terminal with the process's name in front. A setup link goes to RUN_DIR.
AWK_LINES=()
# mawk (Debian, Ubuntu) waits for a full buffer before reading a pipe; this makes it read lines.
[[ "$(awk -W version 2>&1 || true)" == *mawk* ]] && AWK_LINES=(-W interactive)
route() { # name pattern
  awk "${AWK_LINES[@]}" -v name="$1" -v pat="$2" -v out="$LOG_DIR/$1.log" -v link_file="$RUN_DIR/setup-link" '
    { gsub(/\033\[[0-9;?]*[A-Za-z]/, "") }
    /\/setup#token=/ {
      sub(/^[ \t]+/, ""); print > link_file; close(link_file)
      print "    (the setup link is in the summary of make dev)" >> out; fflush(out); next
    }
    { print >> out; fflush(out) }
    $0 ~ pat { printf "  \033[2m%-6s\033[0m %s\n", name, $0; fflush() }'
}

start() { # name pattern command...
  local name="$1" pat="$2"
  shift 2
  : >"$LOG_DIR/$name.log"
  "$@" > >(route "$name" "$pat") 2>&1 &
  pids+=($!)
  names+=("$name")
}

# Fails, with the end of its log, when one of the processes has stopped.
alive() {
  local i n
  for i in "${!pids[@]}"; do
    kill -0 "${pids[$i]}" 2>/dev/null && continue
    n="${names[$i]}"
    c_err "the $n process stopped; the end of target/dev-logs/$n.log:"
    tail -n 25 "$LOG_DIR/$n.log" | sed 's/^/      /'
    return 1
  done
}

# Waits until the address answers with any HTTP status, for at most the given seconds.
wait_http() { # url seconds
  local url="$1" deadline=$((SECONDS + $2)) code
  while [ "$SECONDS" -lt "$deadline" ]; do
    alive || exit 1
    # The web app's first request compiles the page: it can take a minute.
    code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 120 "$url" || true)"
    [ "$code" != 000 ] && return 0
    sleep 1
  done
  return 1
}

# The one-time link while the instance has no administrator, otherwise nothing.
setup_link() {
  local status
  status="$(curl -s --max-time 5 "$API_LOCAL/api/v1/setup/status" || true)"
  case "$status" in *'"initialized":false'*) ;; *) return 0 ;; esac
  if [ -s "$RUN_DIR/setup-link" ]; then
    cat "$RUN_DIR/setup-link"
    return 0
  fi
  # The API prints a link only when it issues one; an earlier start did, so issue a new one.
  c_info "issuing a new setup link (builds the bragnan CLI the first time)" >&2
  # shellcheck disable=SC2086 # CARGO may be a command with arguments
  $CARGO run -q -p bragnan-cli -- setup 2>>"$LOG_DIR/cli.log" | grep -o 'http[^ ]*/setup#token=[^ ]*' || true
}

summary() {
  local link="$1"
  step "Bragnan is running"
  c_ok "web app    $WEB_URL"
  if [ "$IN_VM" = 0 ]; then
    c_info "API        $API_LOCAL (the web app forwards $WEB_URL/api to it)"
  fi
  if [ -n "$link" ]; then
    c_warn "no administrator yet: open this one-time link to create one"
    printf '      %s\n' "$link"
  fi
  if [ "$IN_VM" = 1 ]; then
    c_info "logs       in the VM, target/dev-logs/: make dev-vm-logs follows them, make dev-vm LOGS=1 shows them here"
  else
    c_info "logs       target/dev-logs/: make dev-logs follows them, make dev LOGS=1 shows them here"
  fi
  c_info "Ctrl-C stops the API, the worker and the web app; warnings and errors appear below"
  printf '\n'
}

step "Building the API and the worker"
# One after the other: a fresh rustup installs the toolchain of rust-toolchain.toml on first use,
# and the two builds share the target directory anyway.
# shellcheck disable=SC2086 # CARGO may be a command with arguments
$CARGO build -p bragnan-api
# shellcheck disable=SC2086
$CARGO build -p bragnan-worker

# In the dev VM, the code sandbox runs too, under gVisor, unless DEV_SANDBOX=0 or .env names one.
# DEV_WORKSHOP=1 also builds the workshop's image (ADR-0090), to turn on in Administration.
if [ "$IN_VM" = 1 ] && [ "${DEV_SANDBOX:-1}" = 1 ] && [ -z "${BRAGNAN_SANDBOX_URL:-}" ]; then
  step "The code sandbox (gVisor)"
  if ! grep -q runsc <<<"$(docker info --format '{{json .Runtimes}}' 2>/dev/null || true)"; then
    c_warn "gVisor is not registered with Docker here: the code sandbox stays off"
  else
    docker image inspect bragnan-sandbox-runtime:dev >/dev/null 2>&1 ||
      docker build -q -f deploy/docker/sandbox-runtime.Dockerfile -t bragnan-sandbox-runtime:dev . >/dev/null
    (umask 077 && rand_secret 32 >"$RUN_DIR/sandbox.token")
    export BRAGNAN_SANDBOX_URL=http://127.0.0.1:8095 BRAGNAN_SANDBOX_TOKEN_FILE="$RUN_DIR/sandbox.token"
    export BRAGNAN_SANDBOX_IMAGE=bragnan-sandbox-runtime:dev BRAGNAN_SANDBOX_RUNTIME=runsc
    if [ "${DEV_WORKSHOP:-0}" = 1 ]; then
      c_info "building the workshop's image"
      docker build -q -f deploy/docker/sandbox-workshop.Dockerfile -t bragnan-sandbox-workshop:dev . >/dev/null
      # The controller is not in a container here, so its proxy listens on the VM, which is disposable.
      export BRAGNAN_SANDBOX_WORKSHOP_IMAGE=bragnan-sandbox-workshop:dev BRAGNAN_SANDBOX_PROXY_ON_HOST=true
    fi
    # shellcheck disable=SC2086
    $CARGO build -p bragnan-sandbox
    # shellcheck disable=SC2086
    start sandbox "$SHOW_RUST" $CARGO run -q -p bragnan-sandbox
    c_ok "code sandbox on, with gVisor (DEV_SANDBOX=0 leaves it out)"
  fi
fi

step "Starting the API, the worker and the web app"
# shellcheck disable=SC2086
start api "$SHOW_RUST" $CARGO run -q -p bragnan-api
# shellcheck disable=SC2086
start worker "$SHOW_RUST" $CARGO run -q -p bragnan-worker
if [ -f apps/web/package.json ]; then
  start web "$SHOW_WEB" pnpm --filter @bragnan/web dev
fi

if have curl; then
  wait_http "$API_LOCAL/healthz" 180 || c_warn "the API does not answer on $API_LOCAL yet: see target/dev-logs/api.log"
  if [ -f apps/web/package.json ]; then
    c_info "compiling the web app's first page"
    wait_http "$WEB_LOCAL/" 300 || c_warn "the web app does not answer yet: see target/dev-logs/web.log"
  fi
  summary "$(setup_link)"
else
  c_warn "curl is missing: no summary. The web app will be on $WEB_URL; logs in target/dev-logs/"
fi

status=0
wait -n "${pids[@]}" || status=$?
alive || true
exit "$status"
