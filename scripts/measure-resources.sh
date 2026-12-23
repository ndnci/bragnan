#!/usr/bin/env bash
# Measures what an instance uses, on this machine's Docker, and prints a Markdown report:
# memory and CPU of each container at rest, under API load and under agent-run load, request and
# run latencies (p50, p95, p99), start time, image sizes and data on disk.
#
# The instance is the production setup (the installer and compose.yml, with the images of
# `make docker-build`; SERVER_IMAGE, WEB_IMAGE and TAG choose others) with two changes for the
# measurement only: the demo mode, so that runs use the offline model (no provider, no network,
# no cost: the time a real model takes comes on top), and no API rate limit, since the load comes
# from one address. It runs under a project name of its own and is removed at the end.
#
# Knobs: API_USERS (16), RUN_USERS (4: a person has at most 5 requests running at once), LOAD_SECONDS (60), IDLE_SECONDS (60), SEED_TASKS (300),
# SEED_MEMORIES (300). Write the report somewhere with REPORT=FILE.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
under_guard -- "$@"
cd "$BRAGNAN_ROOT"

SERVER_IMAGE="${SERVER_IMAGE:-bragnan-server}"
WEB_IMAGE="${WEB_IMAGE:-bragnan-web}"
TAG="${TAG:-dev}"
API_USERS="${API_USERS:-16}" RUN_USERS="${RUN_USERS:-4}" LOAD_SECONDS="${LOAD_SECONDS:-60}"
IDLE_SECONDS="${IDLE_SECONDS:-60}" SEED_TASKS="${SEED_TASKS:-300}" SEED_MEMORIES="${SEED_MEMORIES:-300}"
REPORT="${REPORT:-/dev/stdout}"
for img in "$SERVER_IMAGE:$TAG" "$WEB_IMAGE:$TAG"; do
  docker image inspect "$img" >/dev/null 2>&1 || die "image $img is missing: run make docker-build first"
done
have node || die "node is needed for the load generator"

tmp="$(mktemp -d)"
dir="$tmp/bragnan"
project="bragnan-measure-$$"
log="$tmp/out.log"
sampler=""
cleanup() {
  local status=$?
  [ -n "$sampler" ] && kill "$sampler" 2>/dev/null || true
  if [ "$status" -ne 0 ] && [ -f "$log" ]; then tail -n 30 "$log" >&2 || true; fi
  if [ -f "$dir/compose.yml" ]; then dcm down -v --remove-orphans >/dev/null 2>&1 || true; fi
  rm -rf "$tmp"
  exit "$status"
}
trap cleanup EXIT
note() { printf '\033[1m==> %s\033[0m\n' "$*" >&2; }

# Compose with the measurement's changes, without this shell's own BRAGNAN_ settings.
dcm() {
  local -a clear=()
  local v
  while IFS= read -r v; do clear+=(-u "$v"); done < <(compgen -e | grep -E '^(BRAGNAN_|COMPOSE_|POSTGRES_)' || true)
  (cd "$dir" && env "${clear[@]}" docker compose -f compose.yml -f measure.yml "$@")
}

port="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')"
url="http://127.0.0.1:$port"

note "installing (production compose, local images)"
deploy/install/install.sh install --dir "$dir" --project "$project" --http-port "$port" --url "$url" \
  --server-image "$SERVER_IMAGE" --web-image "$WEB_IMAGE" --version "$TAG" --no-search --no-backup --yes >"$log" 2>&1
setup_token="$(grep -o 'setup#token=[A-Za-z0-9_-]*' "$log" | head -n 1 | cut -d= -f2)"
[ -n "$setup_token" ] || die "no setup link in the installer output"
cat >"$dir/measure.yml" <<'EOF'
# Measurement only: the offline model and no rate limit (see scripts/measure-resources.sh).
services:
  api:
    environment: { BRAGNAN_MODE: demo, BRAGNAN_API_RATE_LIMIT: "0" }
  worker:
    environment: { BRAGNAN_MODE: demo, BRAGNAN_API_RATE_LIMIT: "0" }
EOF

ready() {
  curl -fsS -o /dev/null "$url/login" 2>/dev/null &&
    [ "$(docker inspect -f '{{.State.Health.Status}}' "$(dcm ps -q api)" 2>/dev/null)" = healthy ]
}
note "start time (all services stopped, then started)"
dcm stop >/dev/null 2>&1
t0="$(date +%s.%N)"
dcm up -d >/dev/null 2>&1
for _ in $(seq 1 600); do ready && break; sleep 0.2; done
ready || die "the instance did not become ready"
start_seconds="$(python3 -c "import time; print(round(time.time() - $t0, 1))")"

note "first administrator, an API token and the offline model"
token="$(node scripts/measure/load.mjs setup "$url" "$setup_token")"
note "seeding $SEED_TASKS tasks and $SEED_MEMORIES memories"
node scripts/measure/load.mjs seed "$url" "$token" "$SEED_TASKS" "$SEED_MEMORIES"

# Container statistics every couple of seconds, labelled with the current phase.
echo "setup" >"$tmp/phase"
names="$(dcm ps --format '{{.Name}}' | xargs)"
(
  while :; do
    phase="$(cat "$tmp/phase")"
    # shellcheck disable=SC2086
    docker stats --no-stream --format "$phase\t{{.Name}}\t{{.CPUPerc}}\t{{.MemUsage}}" $names >>"$tmp/stats.tsv" 2>/dev/null || true
  done
) &
sampler=$!

phase() { echo "$1" >"$tmp/phase"; }
note "settling, then $IDLE_SECONDS s at rest"
phase settle
sleep 30
phase idle
sleep "$IDLE_SECONDS"
note "API load: $API_USERS clients for $LOAD_SECONDS s"
phase api
node scripts/measure/load.mjs api "$url" "$token" "$API_USERS" "$LOAD_SECONDS" >"$tmp/api.json"
note "run load: $RUN_USERS clients for $LOAD_SECONDS s"
phase runs
node scripts/measure/load.mjs runs "$url" "$token" "$RUN_USERS" "$LOAD_SECONDS" >"$tmp/runs.json"
cp "$tmp/runs.json" "${RUNS_JSON:-/dev/null}"
note "settling, then $IDLE_SECONDS s at rest again"
phase settle
sleep 30
phase after
sleep "$IDLE_SECONDS"
kill "$sampler" 2>/dev/null || true
wait "$sampler" 2>/dev/null || true
sampler=""

volume_mb() {
  local v
  v="$(docker volume ls -q --filter "label=com.docker.compose.project=$project" --filter "label=com.docker.compose.volume=$1")"
  docker run --rm --network none -v "$v:/v:ro" pgvector/pgvector:0.8.1-pg17 du -sm /v | cut -f1
}
image_mb() { docker image inspect -f '{{.Size}}' "$1" | awk '{ printf "%d", $1 / 1000000 }'; }

note "writing the report"
python3 - "$tmp" >"$REPORT" <<EOF
import json, re, statistics, sys, collections
tmp = sys.argv[1]
def mib(text):
    m = re.match(r"([\d.]+)\s*([KMG]i?B)", text.strip())
    if not m: return None
    n, u = float(m.group(1)), m.group(2)
    return n / 1024 if u.startswith("K") else n * 1024 if u.startswith("G") else n
rows = collections.defaultdict(lambda: {"cpu": [], "mem": []})
for line in open(f"{tmp}/stats.tsv"):
    parts = line.rstrip("\n").split("\t")
    if len(parts) != 4: continue
    phase, name, cpu, mem = parts
    service = re.sub(r"^$project-|-\d+$", "", name)
    rows[(phase, service)]["cpu"].append(float(cpu.rstrip("%") or 0))
    m = mib(mem.split("/")[0])
    if m is not None: rows[(phase, service)]["mem"].append(m)
services = ["postgres", "api", "worker", "web"]
labels = {"idle": "At rest", "api": "API load", "runs": "Run load", "after": "At rest after load"}
print("| Phase | Container | Memory, mean | Memory, max | CPU, mean | CPU, max |")
print("|---|---|---|---|---|---|")
for phase in ["idle", "api", "runs", "after"]:
    total_mean = total_max = 0
    for s in services:
        r = rows.get((phase, s))
        if not r or not r["mem"]: continue
        mm, mx = statistics.mean(r["mem"]), max(r["mem"])
        total_mean += mm; total_max += mx
        print(f"| {labels[phase]} | {s} | {mm:.0f} MiB | {mx:.0f} MiB | {statistics.mean(r['cpu']):.1f} % | {max(r['cpu']):.1f} % |")
    print(f"| {labels[phase]} | **all four** | **{total_mean:.0f} MiB** | {total_max:.0f} MiB | | |")
print()
for kind, title in [("api", "API load ($API_USERS clients, $LOAD_SECONDS s)"), ("runs", "Run load ($RUN_USERS clients, $LOAD_SECONDS s)")]:
    data = json.load(open(f"{tmp}/{kind}.json"))
    print(f"**{title}**")
    print()
    print("| Request | Count | Errors | Per second | p50 | p95 | p99 |")
    print("|---|---|---|---|---|---|---|")
    for name, d in data.items():
        print(f"| {name} | {d['requests']} | {d['errors']} | {d['per_second']} | {d['p50_ms']} ms | {d['p95_ms']} ms | {d['p99_ms']} ms |")
    print()
print("| Disk | Size |")
print("|---|---|")
print(f"| Image $SERVER_IMAGE:$TAG (API, worker) | $(image_mb "$SERVER_IMAGE:$TAG") MB |")
print(f"| Image $WEB_IMAGE:$TAG (web) | $(image_mb "$WEB_IMAGE:$TAG") MB |")
print(f"| Image pgvector/pgvector:0.8.1-pg17 | $(image_mb pgvector/pgvector:0.8.1-pg17) MB |")
print(f"| Database volume after the run ($SEED_TASKS tasks, $SEED_MEMORIES memories, the load's writes) | $(volume_mb pgdata) MB |")
print()
print(f"Start time, all services stopped to ready: **$start_seconds s**.")
EOF
cat >>"$REPORT" <<EOF

Measured on $(date -u +%Y-%m-%d) at commit $(git rev-parse --short HEAD): $(lscpu | sed -n 's/^Model name: *//p' | head -n 1),
$(nproc) threads, $(awk '/MemTotal/ { printf "%.0f GB", $2 / 1048576 }' /proc/meminfo) of memory, Linux $(uname -r),
Docker $(docker version -f '{{.Server.Version}}').
EOF
c_ok "report written${REPORT:+ to $REPORT}" >&2
