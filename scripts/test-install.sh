#!/usr/bin/env bash
# End-to-end test of the installer (deploy/install/install.sh) on this machine's Docker, with the
# images bragnan-server:dev, bragnan-web:dev and bragnan-manager:dev (SERVER_IMAGE, WEB_IMAGE and TAG
# choose others; the manager's name follows the server's). It installs into a temporary directory under a project name of its own, so
# nothing else on the machine is touched, and goes through:
#   a copy piped from a checkout (refused), dry run, install, install again (nothing changes),
#   first administrator from the installer, a backup asked through the manager, the manager left out
#   and put back, encrypted and plain backups, restore (data back, previous data kept aside), update, status, uninstall (data kept).
# At the end it removes what it created: its containers, its volumes and its directory.
# ENGINE=podman does all of it on Podman (ADR-0261), as root: the images are then those of Podman
# (docker save bragnan-server:dev | sudo podman load).
# ENGINE=none does it without containers (ADR-0262), as root on a machine with systemd: FOLDER is then the file
# made by scripts/native-archive.sh. Where Podman is installed, the code sandbox runs in it: root's Podman needs the
# image of the server then.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
under_guard -- "$@"
cd "$BRAGNAN_ROOT"

ENGINE="${ENGINE:-docker}"
# /tmp is in memory on many machines, and a version without containers is a folder of more than 1 GB.
if [ "$ENGINE" = none ]; then tmp="$(mktemp -d -p /var/tmp)"; else tmp="$(mktemp -d)"; fi
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"
if [ "$ENGINE" = podman ]; then
  [ "$(id -u)" = 0 ] || die "Bragnan runs on the Podman of root: run this test as root"
  # Everything below says docker, and Podman understands it.
  printf '#!/bin/sh\nexport PODMAN_COMPOSE_WARNING_LOGS=false\nexec podman "$@"\n' >"$tmp/bin/docker"
  chmod 755 "$tmp/bin/docker"
  export PATH="$tmp/bin:$PATH"
fi

without_containers() { [ "$ENGINE" = none ]; }
if without_containers; then
  [ "$(id -u)" = 0 ] || die "without containers, Bragnan is made of services of the machine: run this test as root"
  [ -f "${FOLDER:-}" ] || die "FOLDER=FILE: make it with scripts/native-archive.sh"
fi

SERVER_IMAGE="${SERVER_IMAGE:-bragnan-server}"
WEB_IMAGE="${WEB_IMAGE:-bragnan-web}"
TAG="${TAG:-dev}"
manager_image="bragnan-manager"
case "$SERVER_IMAGE" in */*) manager_image="${SERVER_IMAGE%/*}/bragnan-manager" ;; esac
for img in "$SERVER_IMAGE:$TAG" "$WEB_IMAGE:$TAG" "$manager_image:$TAG"; do
  if without_containers; then break; fi
  docker image inspect "$img" >/dev/null 2>&1 || die "image $img is missing: build it first (deploy/docker/)"
done

dir="$tmp/bragnan"
project="bragnan-it-$$"
installer="$BRAGNAN_ROOT/deploy/install/install.sh"
log="$tmp/out.log"
step_no=0
step() {
  step_no=$((step_no + 1))
  printf '\n\033[1m[%d] %s\033[0m\n' "$step_no" "$*"
}
check() { # description, then the test
  local what="$1"
  shift
  if "$@"; then c_ok "$what"; else die "FAILED: $what"; fi
}

# What answers for Compose: `docker compose`, or the version's own program.
compose() {
  if [ "$ENGINE" = none ]; then
    "$dir/versions/$(sed -n 's/^BRAGNAN_VERSION=//p' "$dir/.env")/usr/local/bin/bragnan-native" native --dir "$dir" "$@"
  else
    (cd "$dir" && docker compose "$@")
  fi
}
# Everything of this install that runs, or is there to be started: containers, or units.
there() { # [service]
  if [ "$ENGINE" = none ]; then
    systemctl list-unit-files --no-legend "$project-${1:-*}.service" | grep -v '^$' || true
  else
    docker ps -aq --filter "label=com.docker.compose.project=$project" ${1:+--filter "label=com.docker.compose.service=$1"}
  fi
}
export -f compose

cleanup() {
  local status=$?
  if [ "$status" -ne 0 ] && [ -f "$log" ]; then
    echo "--- last installer output ---" >&2
    tail -n 40 "$log" >&2 || true
    if [ -f "$dir/compose.yml" ]; then compose logs --tail 40 postgres api worker 2>&1 | tail -n 60 >&2 || true; fi
  fi
  if [ -f "$dir/compose.yml" ]; then compose down -v --remove-orphans >/dev/null 2>&1 || true; fi
  local unit="/etc/systemd/system/$project-containers.service"
  if [ -f "$unit" ]; then
    systemctl disable --now "$project-containers.service" >/dev/null 2>&1 || true
    rm -f "$unit"
    systemctl daemon-reload || true
  fi
  if without_containers; then
    rm -rf "$tmp"
    exit "$status"
  fi
  local v
  for v in $(docker volume ls -q --filter "label=com.docker.compose.project=$project") \
    $(docker volume ls -q --filter "label=bragnan.restore-of" | grep "^${project}_" || true); do
    docker volume rm -f "$v" >/dev/null 2>&1 || true
  done
  rm -rf "$tmp"
  exit "$status"
}
trap cleanup EXIT

# age encrypts the backups; when it is not installed here, take Debian's into the temp directory.
if ! have age; then
  docker run --rm -v "$tmp/bin:/out" docker.io/library/debian:trixie-slim sh -c \
    'apt-get update -qq >/dev/null && apt-get install -y -qq age >/dev/null && cp /usr/bin/age /usr/bin/age-keygen /out/ && chown '"$(id -u):$(id -g)"' /out/age /out/age-keygen'
  export PATH="$tmp/bin:$PATH"
fi
age-keygen -o "$tmp/age.key" 2>/dev/null
recipient="$(age-keygen -y "$tmp/age.key")"

port="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')"
url="http://127.0.0.1:$port"
common=(--dir "$dir" --project "$project" --http-port "$port" --server-image "$SERVER_IMAGE"
  --web-image "$WEB_IMAGE" --version "$TAG" --yes)
# Without a word about the engine, it is Docker: what everyone's command does.
[ "$ENGINE" = docker ] || common+=(--engine "$ENGINE" --install-deps)
if without_containers; then common+=(--folder "$FOLDER"); fi
psql() { compose exec -T postgres psql -U postgres -d bragnan -tAq -c "$1"; }
objects() { docker volume ls -q --filter "label=com.docker.compose.project=$project" --filter label=com.docker.compose.volume=objects; }
in_objects() {
  if without_containers; then
    compose run -v "$dir/data/objects:/data" --entrypoint sh folder -c "$1"
  else
    docker run --rm --network none -v "$(objects):/data" pgvector/pgvector:0.8.7-pg17 sh -c "$1"
  fi
}
manager_up() { compose exec -T manager bragnan-manager check; }
manager_url() {
  local at=127.0.0.1
  if [ "$ENGINE" = none ]; then at="$(awk '$2 == "manager" { print $1; exit }' "$dir/native/hosts")"; fi
  echo "http://$at:8097$1"
}
manager_api() { # curl's options, then the path
  compose exec -T manager curl -fsS -H "Authorization: Bearer $(cat "$dir/manager/token")" "${@:1:$#-1}" "$(manager_url "${*: -1}")"
}
# Waits for what a slow machine does later: a command, tried until it succeeds, for 30 seconds at most.
comes() {
  for _ in $(seq 120); do
    if "$@"; then return 0; fi
    sleep 0.25
  done
  return 1
}
# How the manager's job ended. It does not answer while a restore replaces it.
job_state() {
  local state=running
  for _ in $(seq 300); do
    state="$(manager_api /v1/status 2>/dev/null |
      python3 -c 'import json, sys; print((json.load(sys.stdin).get("job") or {}).get("state", ""))' 2>/dev/null)" || state=running
    [ "$state" = running ] || break
    sleep 2
  done
  echo "$state"
}
export -f manager_api manager_url
export dir ENGINE
key_sum() {
  if without_containers; then sha256sum "$dir/secrets/master.key" | cut -d' ' -f1; return; fi
  docker run --rm --network none -v "$dir/secrets:/s:ro" pgvector/pgvector:0.8.7-pg17 sha256sum /s/master.key | cut -d' ' -f1
}

kept_files() {
  if without_containers; then
    compgen -G "$dir/data/*-before-restore-*" >/dev/null
  else
    [ -n "$(docker volume ls -q --filter "label=bragnan.restore-of=$(objects)")" ]
  fi
}
kept_database() {
  if without_containers; then
    [ -s "$dir/data/pgdata/PG_VERSION" ]
  else
    [ -n "$(docker volume ls -q --filter "label=com.docker.compose.project=$project" --filter label=com.docker.compose.volume=pgdata)" ]
  fi
}
delete="$ENGINE volume rm"
if without_containers; then delete="rm -rf $dir"; fi

step "piped into a shell"
check "a copy that is not from a release is refused when piped" bash -c \
  "! bash -s -- check <'$installer' >'$log' 2>&1 && grep -q 'not from a release' '$log'"

step "dry run changes nothing"
"$installer" install "${common[@]}" --url "$url" --dry-run >"$log" 2>&1
check "dry run says what it would do" grep -q "would set: BRAGNAN_PUBLIC_URL=$url" "$log"
check "no directory was created" test ! -e "$dir"
check "nothing was created to run" test -z "$(there)"
"$installer" install "${common[@]}" --url "$url" --dry-run --sandbox >"$log" 2>&1
check "with --sandbox it would run programs under gVisor" grep -q "would set: BRAGNAN_SANDBOX_RUNTIME=runsc" "$log"
check "and pin the runtime image to the release" grep -q "would set: BRAGNAN_SANDBOX_IMAGE=.*bragnan-sandbox-runtime:$TAG" "$log"
check "and name the app build image, downloaded only when turned on" grep -q "would set: BRAGNAN_SANDBOX_BUILD_IMAGE=.*bragnan-sandbox-build:$TAG" "$log"
check "and the browser image, the same way" grep -q "would set: BRAGNAN_SANDBOX_BROWSER_IMAGE=.*bragnan-sandbox-browser:$TAG" "$log"
check "and leave the choice of sites to the app" grep -qF "would set: BRAGNAN_SANDBOX_EGRESS_ALLOW=*" "$log"
check "and the workshop image, the same way" grep -q "would set: BRAGNAN_SANDBOX_WORKSHOP_IMAGE=.*bragnan-sandbox-workshop:$TAG" "$log"
"$installer" install "${common[@]}" --url "$url" --dry-run --mode free >"$log" 2>&1
check "with --mode it says how free the assistant is at first" grep -q "would set: BRAGNAN_INSTALL_MODE=free" "$log"
check "an unknown mode is refused" bash -c "! '$installer' install --dir '$dir' --mode wild --dry-run --yes >/dev/null 2>&1"
"$installer" install "${common[@]}" --url "$url" --dry-run --kits data,maths >"$log" 2>&1
check "with --kits it says which science kits to install" grep -q "would set: BRAGNAN_INSTALL_KITS=data,maths" "$log"
check "an unknown kit is refused" bash -c "! '$installer' install --dir '$dir' --kits data,everything --dry-run --yes >/dev/null 2>&1"
"$installer" install "${common[@]}" --url "$url" --dry-run >"$log" 2>&1
check "without an answer, web search is installed" grep -q "would set: BRAGNAN_WEB_SEARCH=searxng" "$log"
check "and memory search keeps to words" bash -c "! grep -q BRAGNAN_INSTALL_MEMORY_SEARCH '$log'"
"$installer" install "${common[@]}" --url "$url" --dry-run --no-search >"$log" 2>&1
check "with --no-search it is left out" bash -c "! grep -q BRAGNAN_WEB_SEARCH '$log'"
"$installer" install "${common[@]}" --url "$url" --dry-run --memory-search >"$log" 2>&1
check "with --memory-search it says that memory search gets its model" grep -q "would set: BRAGNAN_INSTALL_MEMORY_SEARCH=on" "$log"
"$installer" install "${common[@]}" --url "$url" --dry-run >"$log" 2>&1
check "without an answer it is counted, and says what is sent" bash -c "grep -q 'would set: BRAGNAN_INSTALL_COUNT=on' '$log' && grep -q 'a random number made for this' '$log'"
"$installer" install "${common[@]}" --url "$url" --dry-run --no-count >"$log" 2>&1
check "with --no-count nothing is sent" grep -q "would set: BRAGNAN_INSTALL_COUNT=off" "$log"
"$installer" install "${common[@]}" --url "$url" --dry-run --no-sandbox --kits data >"$log" 2>&1
check "without the sandbox no kit is asked for" bash -c "! grep -q BRAGNAN_INSTALL_KITS '$log'"

"$installer" install "${common[@]}" --url "$url" --dry-run --browser light >"$log" 2>&1
check "with --browser it says which browser the assistant has" grep -q "would set: BRAGNAN_INSTALL_BROWSER=light" "$log"
check "an unknown browser is refused" bash -c "! '$installer' install --dir '$dir' --browser netscape --dry-run --yes >/dev/null 2>&1"
"$installer" install "${common[@]}" --url "$url" --dry-run --no-sandbox --browser light >"$log" 2>&1
check "without the sandbox no browser is chosen" bash -c "! grep -q BRAGNAN_INSTALL_BROWSER '$log'"
"$installer" install "${common[@]}" --url "$url" --dry-run --helpers-browser same >"$log" 2>&1
check "with --helpers-browser it says which one helpers have" grep -q "would set: BRAGNAN_INSTALL_HELPERS_BROWSER=same" "$log"
check "a browser helpers cannot have is refused" bash -c "! '$installer' install --dir '$dir' --helpers-browser chrome --dry-run --yes >/dev/null 2>&1"
"$installer" install "${common[@]}" --url "$url" --dry-run --layout classic >"$log" 2>&1
check "with --layout it says how the home screen is arranged" grep -q "would set: BRAGNAN_INSTALL_LAYOUT=classic" "$log"
check "an unknown arrangement is refused" bash -c "! '$installer' install --dir '$dir' --layout upside-down --dry-run --yes >/dev/null 2>&1"
"$installer" install "${common[@]}" --url "$url" --dry-run --features openai_api --no-features wake_phrase >"$log" 2>&1
check "with --features and --no-features it says what is on and off" grep -q "would set: BRAGNAN_INSTALL_FEATURES=-wake_phrase,openai_api" "$log"
"$installer" install "${common[@]}" --url "$url" --dry-run --no-sandbox --features browser >"$log" 2>&1
check "without the sandbox, what runs in it stays off" bash -c "! grep -q BRAGNAN_INSTALL_FEATURES '$log'"
check "an unknown feature is refused" bash -c "! '$installer' install --dir '$dir' --features teleport --dry-run --yes >/dev/null 2>&1"

step "install"
# Not counted: this one lives for a few minutes.
"$installer" install "${common[@]}" --url "$url" --age-recipient "$recipient" --mode free-for-admins --no-search --no-count >"$log" 2>&1
check "a one-time setup link is printed" grep -q "$url/setup#token=" "$log"
check "it ends on a summary with the address" bash -c "grep -q 'Bragnan is ready' '$log' && grep -q 'Open *$url' '$log'"
check "no password is printed" bash -c "! grep -q -e \"$(grep '^POSTGRES_SUPERUSER_PASSWORD=' "$dir/.env" | cut -d= -f2)\" '$log'"
check "the web app answers" curl -fsS -o /dev/null "$url/login"
check ".env is private (600)" test "$(stat -c %a "$dir/.env")" = 600
check "the install directory is private (700)" test "$(stat -c %a "$dir")" = 700
check "the master key belongs to the server's user" test "$(stat -c %u "$dir/secrets/master.key")" != "$(id -u)"
check "the installer copied itself" test -x "$dir/install.sh"
check "the manager answers" manager_up
check "its token is private (600)" test "$(stat -c %a "$dir/manager/token")" = 600
check "the server has its own copy of it" test -s "$dir/secrets/manager.token"
check "an unknown part is refused" bash -c "! '$dir/install.sh' component add everything >/dev/null 2>&1"
env_before="$(sha256sum <"$dir/.env")"
"$dir/install.sh" component add relaynest --dry-run --yes >"$log" 2>&1
check "adding Relaynest says what it would set" grep -q "BRAGNAN_RELAYNEST_URL=http://relaynest-api:3333" "$log"
"$dir/install.sh" component add search --dry-run --yes >"$log" 2>&1
check "adding web search says what it would set" grep -q "BRAGNAN_SEARCH_URL=http://search:8080" "$log"
check "and that the assistant uses it at once" grep -q "BRAGNAN_WEB_SEARCH=searxng" "$log"
check "with a secret of its own, never printed" grep -q "BRAGNAN_SEARXNG_SECRET=<random>" "$log"
"$dir/install.sh" component add signal --dry-run --yes >"$log" 2>&1
check "adding Signal says what it would set" grep -q "BRAGNAN_SIGNAL_URL=http://signal:8080" "$log"
"$dir/install.sh" component add tunnels --dry-run --yes >"$log" 2>&1
check "adding the tunnels says what it would set" grep -q "BRAGNAN_TUNNELS_URL=http://tunnels:8098" "$log"
"$dir/install.sh" component add models --dry-run --yes >"$log" 2>&1
check "adding the local models says what it would set" grep -q "BRAGNAN_LOCAL_MODELS_URL=http://models:8080" "$log"
check "and leaves memory to the rest of the server" grep -qE "BRAGNAN_LOCAL_MODELS_MEMORY=[0-9]+m" "$log"
check "they are not installed unless asked for" bash -c "! grep -q 'COMPOSE_PROFILES=.*models' '$dir/.env'"
check "deleting models goes with removing that part only" bash -c "! '$dir/install.sh' component remove voice --delete-models --dry-run --yes >/dev/null 2>&1"
check "a dry run changes nothing" test "$(sha256sum <"$dir/.env")" = "$env_before"
for bad in "203.0.113.7" "*.example.org" "Example.org" "a.example.org;reboot" "localhost"; do
  check "a main domain such as $bad is refused" bash -c "! '$dir/install.sh' main-domain '$bad' --dry-run --yes >/dev/null 2>&1"
done
for bad in "postgres 1024" "worker 64" "worker 4g" "worker 0" "worker 99999999" "worker"; do
  # shellcheck disable=SC2086
  check "the memory of \"$bad\" is refused" bash -c "! '$dir/install.sh' memory $bad --dry-run --yes >/dev/null 2>&1"
done
"$dir/install.sh" memory worker 1536 --dry-run --yes >"$log" 2>&1
check "the memory of a service is one variable" grep -q "would set:.*BRAGNAN_WORKER_MEMORY=1536m" "$log"
"$dir/install.sh" memory worker default --dry-run --yes >"$log" 2>&1
check "a service that has its own default already changes nothing" grep -q "nothing to change" "$log"
for bad in "" "maybe" "on off"; do
  # shellcheck disable=SC2086
  check "\"terminal $bad\" is refused" bash -c "! '$dir/install.sh' terminal $bad --dry-run --yes >/dev/null 2>&1"
done
"$dir/install.sh" main-domain bragnan.example.org --dry-run --yes >"$log" 2>&1
check "a new main domain says what it would set" grep -q "BRAGNAN_PUBLIC_URL=https://bragnan.example.org" "$log"
check "and a dry run changes nothing there either" test "$(sha256sum <"$dir/.env")" = "$env_before"

if [ "$ENGINE" = podman ]; then
  check "the engine is kept with the installation" grep -qx "BRAGNAN_ENGINE=podman" "$dir/.env"
  check "another engine is refused for it" bash -c "! '$dir/install.sh' install --engine docker --yes >/dev/null 2>&1"
  check "its containers start with the machine" systemctl is-enabled --quiet "$project-containers.service"
  # What the start of the machine does: nothing of Bragnan runs, then the unit.
  # shellcheck disable=SC2046 # one container a word
  podman stop --time 20 $(podman ps -q --filter "label=com.docker.compose.project=$project") >/dev/null
  systemctl restart "$project-containers.service"
  check "and they do" curl -fsS -o /dev/null --retry 30 --retry-delay 2 --retry-all-errors "$url/login"
fi

if without_containers; then
  check "the engine is kept with the installation" grep -qx "BRAGNAN_ENGINE=none" "$dir/.env"
  check "another engine is refused for it" bash -c "! '$dir/install.sh' install --engine docker --yes >/dev/null 2>&1"
  check "its services start with the machine" systemctl is-enabled --quiet "$project.target"
  for service in postgres api worker web; do
    check "$service does not run as root" grep -qxE 'bragnan(-db|-web)?' <<<"$(systemctl show -p User --value "$project-$service.service")"
  done
  check "the database is not reached from outside" bash -c "! (exec 3<>'/dev/tcp/$(hostname -I | cut -d' ' -f1)/5432') 2>/dev/null"
  # What a crash is: the service comes back by itself.
  systemctl kill -s KILL "$project-web.service"
  check "a service that dies comes back" curl -fsS -o /dev/null --retry 30 --retry-delay 2 --retry-all-errors "$url/login"
  # What the start of the machine does.
  systemctl stop "$project-*.service"
  systemctl restart "$project.target"
  check "and all of it does with the machine" curl -fsS -o /dev/null --retry 60 --retry-delay 2 --retry-all-errors "$url/login"
fi

step "install again: nothing changes"
env_before="$(sha256sum <"$dir/.env")"
key_before="$(key_sum)"
"$dir/install.sh" install --yes >"$log" 2>&1
check ".env is unchanged" test "$(sha256sum <"$dir/.env")" = "$env_before"
check "the master key is unchanged" test "$(key_sum)" = "$key_before"
check "no compose file was replaced" bash -c "! ls '$dir' | grep -q before-"

step "first administrator from the installer"
printf 'short\n' >"$tmp/weak"
printf 'correct horse battery staple 42\n' >"$tmp/password"
admin=(--admin-email admin@example.org --admin-name Ada)
"$dir/install.sh" install --yes "${admin[@]}" --admin-password-file "$tmp/weak" >"$log" 2>&1
check "a weak password is refused, with the reason" grep -q "not created: the password needs at least 12 characters" "$log"
check "and the setup link is offered instead" grep -q "$url/setup#token=" "$log"
"$dir/install.sh" install --yes "${admin[@]}" --admin-password-file "$tmp/password" >"$log" 2>&1
check "the administrator is created" grep -q "administrator admin@example.org created" "$log"
check "the summary says who signs in" grep -q "Sign in *admin@example.org" "$log"
check "the password is not printed" bash -c "! grep -q 'correct horse' '$log'"
check "they can sign in" curl -fsS -o /dev/null -H 'Content-Type: application/json' -H "Origin: $url" \
  -d '{"email":"admin@example.org","password":"correct horse battery staple 42"}' "$url/api/v1/auth/login"
check "a new setup link is refused once set up" bash -c "'$dir/install.sh' setup-link 2>&1 | grep -q 'already set up'"
in_objects 'echo original > /data/restore-marker && chown 10001:10001 /data/restore-marker'
check "the user is in the database" test "$(psql "SELECT display_name FROM users")" = Ada
check "the assistant is as free as the installer was told" \
  test "$(psql "SELECT autonomy_admins || ' ' || autonomy_others FROM instance_settings")" = "free careful"

step "a backup asked through the manager"
check "without its token, the manager refuses" bash -c "! compose exec -T manager curl -fsS -o /dev/null -X POST -d '{\"kind\":\"backup\"}' $(manager_url /v1/jobs)"
check "an action it does not know is refused" bash -c "! manager_api -X POST -d '{\"kind\":\"shell\",\"command\":\"id\"}' /v1/jobs >/dev/null"
manager_api -X POST -d '{"kind":"backup"}' /v1/jobs >/dev/null
check "the backup job finished" test "$(job_state)" = "done"
check "it is recorded for Health" test "$(psql "SELECT count(*) FROM backup_runs WHERE ok")" -ge 1
check "the manager's backup sits with the others" test -n "$(find "$dir/backups" -name "bragnan-*.tar*" ! -name "*.sha256")"

step "a terminal of the server"
code() { # the one of the authenticator app, now, for the key that was shown
  python3 - "$1" <<'CODE'
import base64, hashlib, hmac, struct, sys, time
key = base64.b32decode(sys.argv[1])
mac = hmac.new(key, struct.pack(">Q", int(time.time()) // 30), hashlib.sha1).digest()
at = mac[-1] & 15
print(f"{(struct.unpack('>I', mac[at:at + 4])[0] & 0x7FFFFFFF) % 10**6:06d}")
CODE
}
field() { python3 -c 'import json, sys; print(json.load(sys.stdin).get(sys.argv[1], ""))' "$1"; }
ask_terminal() { # the code
  manager_api -X POST -H "Content-Type: application/json" \
    -d "{\"owner\":\"test\",\"who\":\"test\",\"code\":\"$1\",\"keep\":600,\"cols\":80,\"rows\":24}" /v1/terminal
}
check "none is allowed at first" test "$(manager_api /v1/terminal | field can)" = not_allowed
check "nor opened" bash -c "! manager_api -X POST -H 'Content-Type: application/json' -d '{\"owner\":\"test\",\"who\":\"test\",\"code\":\"000000\",\"cols\":80,\"rows\":24}' /v1/terminal >/dev/null 2>&1"
"$dir/install.sh" terminal on --yes >"$log" 2>&1
key="$(sed -n 's/^Or type this key in the app: //p' "$log")"
check "the installer shows the key once" test -n "$key"
check "and it is for the manager alone" test "$(stat -c %a "$dir/manager/terminal.json")" = 600
terminal="$(ask_terminal "$(code "$key")" | field id)"
check "a code opens one" test -n "$terminal"
check "that nobody else can use" bash -c "! manager_api -H 'x-bragnan-session: another' /v1/terminal/$terminal >/dev/null 2>&1"
# Looked at before anything is typed: a shell that has ended is gone, with what it said.
manager_api --no-buffer --max-time 60 -H "x-bragnan-session: test" "/v1/terminal/$terminal" >"$tmp/terminal.said" &
looks=$!
check "it says what is on its screen" comes test -s "$tmp/terminal.said"
manager_api -X POST -H "x-bragnan-session: test" --data-binary "echo \"it is \$(hostname) \$(id -un) at \$PWD\"; exit
" "/v1/terminal/$terminal/typed"
wait "$looks" || true
shown="$(python3 -c 'import base64, sys
print(b"".join(base64.b64decode(l[6:]) for l in sys.stdin if l.startswith("data: ") and l.strip() not in ("data: left",)).decode(errors="replace"))' <"$tmp/terminal.said")"
check "it is a shell of this machine, as the owner of the folder" grep -q "it is $(hostname) $(stat -c %U "$dir") at" <<<"$shown"
check "its log is on the machine" grep -q " opened test" "$dir/manager/terminal.log"
check "the code is still good for the same session" test "$(manager_api -H "x-bragnan-session: test" "/v1/terminal?keep=600" | field trusted)" -gt 0
check "and for no other" bash -c "! manager_api -X POST -H 'Content-Type: application/json' -d '{\"owner\":\"another\",\"who\":\"test\",\"code\":\"\",\"keep\":600,\"cols\":80,\"rows\":24}' /v1/terminal >/dev/null 2>&1"
terminal="$(ask_terminal "" | field id)"
check "another terminal opens without one" test -n "$terminal"
# Typed at once, while the shell still starts: nothing of it is lost. The file goes once the shell says that it is there.
manager_api -X POST -H "x-bragnan-session: test" --data-binary "mkdir -p '$dir/received' && cd '$dir/received' && : >'$dir/in-received'
" "/v1/terminal/$terminal/typed"
check "a terminal changes its folder" comes test -e "$dir/in-received"
rm -f "$dir/in-received"
send_file() { # the name, then where it should land
  manager_api -X POST -H "x-bragnan-session: test" --data-binary "from my computer" \
    "/v1/terminal/$terminal/files?who=test&name=$1&size=16&place=$2"
}
sent="$(send_file "two%20words.txt" here)"
check "a file lands in the folder the terminal is in" test "$(field landed <<<"$sent")" = here
check "all of it" test "$(cat "$dir/received/two words.txt")" = "from my computer"
check "and it belongs to the person who has the shell" test "$(stat -c %U "$dir/received/two words.txt")" = "$(stat -c %U "$dir")"
again="$(send_file "two%20words.txt" here | field path)"
check "one with the same name replaces nothing" test "$again" != "$(field path <<<"$sent")"
dollar="$(send_file "%24HOME" here | field path)"
check "a name with a dollar in it stays as it is" test "$dollar" = "$dir/received/\$HOME"
apart="$(send_file picture.png apart | field path)"
check "a pasted picture lands in a folder of its own" test "$(cat "$apart")" = "from my computer"
rm -rf "${apart%/*}" "$dir/received"
manager_api -X DELETE -H "x-bragnan-session: test" "/v1/terminal/$terminal"
"$dir/install.sh" terminal off --yes >"$log" 2>&1
check "and none is allowed any more" test "$(manager_api /v1/terminal | field can)" = not_allowed

step "work under way, and restarting Bragnan"
check "the worker that starts takes work" test "$(psql "SELECT count(*) FROM maintenance")" = 0
"$dir/install.sh" work pause --yes >"$log" 2>&1
check "work is paused" test "$(psql "SELECT kind FROM maintenance WHERE until > now()")" = reboot
"$dir/install.sh" work resume --yes >"$log" 2>&1
check "and goes on" test "$(psql "SELECT count(*) FROM maintenance")" = 0
check "Bragnan restarts" bash -c "'$dir/install.sh' restart --yes >'$log' 2>&1"
check "and takes work again" test "$(psql "SELECT count(*) FROM maintenance")" = 0

step "the manager can be left out, and put back"
"$dir/install.sh" install --yes --no-manager >"$log" 2>&1
check "it is removed" test -z "$(there manager)"
check "and stays off" grep -q '^BRAGNAN_MANAGER=off' "$dir/.env"
check "the web app still answers" curl -fsS -o /dev/null "$url/login"
"$dir/install.sh" install --yes --manager >"$log" 2>&1
check "--manager puts it back" manager_up

step "encrypted backup"
"$dir/install.sh" backup >"$log" 2>&1
enc="$(find "$dir/backups" -name "bragnan-*.tar.age" | sort | tail -n 1)"
check "an encrypted backup and its checksum are written" test -s "$enc" -a -s "$enc.sha256"
check "the backup is private (600)" test "$(stat -c %a "$enc")" = 600
check "it is not readable without the key" bash -c "! tar -tf '$enc' >/dev/null 2>&1"
check "it holds the database, the files and the vault key" \
  bash -c "age -d -i '$tmp/age.key' '$enc' | tar -t | sort | tr '\n' ' ' | grep -q 'database.dump ./manifest.json ./master.key ./objects.tar'"

step "plain backup"
sed -i 's/^BACKUP_AGE_RECIPIENT=.*/BACKUP_AGE_RECIPIENT=/' "$dir/.env"
"$dir/install.sh" backup >"$log" 2>&1
plain="$(find "$dir/backups" -name "bragnan-*.tar" | sort | tail -n 1)"
check "a plain backup is written, with a warning" grep -q "not encrypted" "$log"
check "it leaves the vault key out" bash -c "! tar -tf '$plain' | grep -q master.key"
sed -i "s/^BACKUP_AGE_RECIPIENT=.*/BACKUP_AGE_RECIPIENT=$recipient/" "$dir/.env"

step "change the data, then restore the encrypted backup"
psql "UPDATE users SET display_name = 'Changed'"
in_objects 'echo changed > /data/restore-marker'
check "a corrupted backup is refused" bash -c "cp '$enc' '$tmp/bad.tar.age'; printf '%064d\\n' 0 > '$tmp/bad.tar.age.sha256'; ! '$dir/install.sh' restore '$tmp/bad.tar.age' --identity '$tmp/age.key' --yes >/dev/null 2>&1"
"$dir/install.sh" restore "$enc" --identity "$tmp/age.key" --yes >"$log" 2>&1
check "the user is back" test "$(psql "SELECT display_name FROM users")" = Ada
check "the files are back" test "$(in_objects 'cat /data/restore-marker')" = original
check "the replaced database is kept" test -n "$(psql "SELECT datname FROM pg_database WHERE datname LIKE 'bragnan_before_restore_%'")"
check "the replaced files are kept" kept_files
check "a safety backup was taken first" grep -q "before the restore" "$log"
check "the web app answers after the restore" curl -fsS -o /dev/null "$url/login"
check "the API still signs the user in" bash -c "curl -fsS -o /dev/null -H 'Content-Type: application/json' -H 'Origin: $url' -d '{\"email\":\"admin@example.org\",\"password\":\"correct horse battery staple 42\"}' '$url/api/v1/auth/login'"

step "restore the plain backup (no vault key in it)"
"$dir/install.sh" restore "$plain" --yes --no-backup >"$log" 2>&1
check "it keeps the current vault key" grep -q "the current secrets/master.key stays" "$log"
check "the user is there" test "$(psql "SELECT display_name FROM users")" = Ada

step "a restore asked through the manager"
psql "UPDATE users SET display_name = 'Changed again'"
in_objects 'echo changed again > /data/restore-marker'
sed -i 's/^BACKUP_AGE_RECIPIENT=.*/BACKUP_AGE_RECIPIENT=/' "$dir/.env"
listed="$(manager_api /v1/status | python3 -c 'import json, sys
for b in json.load(sys.stdin)["backups"]: print(b["file"], b.get("blocked"))')"
check "the plain backup is listed and can be restored" grep -qx "$(basename "$plain") None" <<<"$listed"
check "an encrypted one is listed with its reason" grep -qx "$(basename "$enc") encrypted" <<<"$listed"
check "a file that is not a backup of the list is refused" bash -c "! manager_api -X POST -d '{\"kind\":\"restore\",\"file\":\"../.env\"}' /v1/jobs >/dev/null"
aside_before="$(psql "SELECT count(*) FROM pg_database WHERE datname LIKE 'bragnan_before_restore_%'")"
manager_api -X POST -d "{\"kind\":\"restore\",\"file\":\"$(basename "$plain")\"}" /v1/jobs >/dev/null
check "the restore finished" test "$(job_state)" = "done"
check "the user is back as in the backup" test "$(psql "SELECT display_name FROM users")" = Ada
check "nothing is left aside: the backup made first has it" \
  test "$(psql "SELECT count(*) FROM pg_database WHERE datname LIKE 'bragnan_before_restore_%'")" = "$aside_before"
check "that backup is recorded for Health" test "$(psql "SELECT at > now() - interval '15 minutes' FROM backup_runs WHERE ok ORDER BY at DESC LIMIT 1")" = t

step "a backup Bragnan cannot run with"
psql "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (99990101000001, 'of a later version', true, '', 0)"
"$dir/install.sh" backup >"$log" 2>&1
broken="$(find "$dir/backups" -name "bragnan-*.tar" | sort | tail -n 1)"
psql "DELETE FROM _sqlx_migrations WHERE version = 99990101000001"
psql "UPDATE users SET display_name = 'Before'"
check "the restore fails" bash -c "! '$dir/install.sh' restore '$broken' --yes >'$log' 2>&1"
if [ "${ENGINE:-docker}" = podman ]; then
  check "nothing was started again without end" test "$(docker ps -aq --filter "name=$project" | xargs docker inspect --format '{{.RestartCount}}' | sort -n | tail -n 1)" -le 50
fi
check "and says that everything is as before" grep -q "your data is back as it was before" "$log"
check "the data of before is back" test "$(psql "SELECT display_name FROM users")" = Before
check "Bragnan answers again" curl -fsS -o /dev/null "$url/login"
newer="$tmp/newer"
mkdir -p "$newer"
tar -C "$newer" -xf "$plain"
sed -i 's/"bragnan_version":"[^"]*"/"bragnan_version":"999.0.0"/' "$newer/manifest.json"
tar -C "$newer" -cf "$tmp/newer.tar" .
version_was="$(sed -n 's/^BRAGNAN_VERSION=//p' "$dir/.env")"
sed -i 's/^BRAGNAN_VERSION=.*/BRAGNAN_VERSION=0.9.0/' "$dir/.env"
check "a backup of a newer version is refused before anything changes" \
  bash -c "! '$dir/install.sh' restore '$tmp/newer.tar' --yes >'$log' 2>&1 && grep -q 'update Bragnan first' '$log'"
sed -i "s/^BRAGNAN_VERSION=.*/BRAGNAN_VERSION=$version_was/; s/^BACKUP_AGE_RECIPIENT=.*/BACKUP_AGE_RECIPIENT=$recipient/" "$dir/.env"
psql "UPDATE users SET display_name = 'Ada'"

step "update from a release tarball (same images; a backup comes first)"
mkdir -p "$tmp/release/bragnan-deploy-$TAG"
cp -R deploy/compose/compose.yml deploy/compose/Caddyfile deploy/compose/initdb deploy/install/install.sh "$tmp/release/bragnan-deploy-$TAG/"
echo "# changed in this release" >>"$tmp/release/bragnan-deploy-$TAG/Caddyfile"
tar -C "$tmp/release" -czf "$tmp/release/bragnan-deploy-$TAG.tar.gz" "bragnan-deploy-$TAG"
(cd "$tmp/release" && sha256sum "bragnan-deploy-$TAG.tar.gz" >"bragnan-deploy-$TAG.tar.gz.sha256")
check "a tarball with a wrong checksum is refused before anything changes" bash -c \
  "! '$dir/install.sh' update --bundle '$tmp/release/bragnan-deploy-$TAG.tar.gz' --sha256 0000 --yes >/dev/null 2>&1 && ! ls '$dir' | grep -q before-"
count_before="$(find "$dir/backups" -name "*.sha256" | wc -l)"
"$dir/install.sh" update --bundle "$tmp/release/bragnan-deploy-$TAG.tar.gz" --version "$TAG" --pull missing --yes --count >"$log" 2>&1
check "the changed file is replaced, the previous one kept" bash -c "grep -q 'changed in this release' '$dir/Caddyfile' && ls '$dir' | grep -q '^Caddyfile.before-'"
check "a backup was taken" test "$(find "$dir/backups" -name "*.sha256" | wc -l)" -gt "$count_before"
check "the web app answers after the update" curl -fsS -o /dev/null "$url/login"
check "an update follows --count and --no-count too" grep -qx "BRAGNAN_INSTALL_COUNT=on" "$dir/.env"

if without_containers; then
  step "another version, then back to the one that made a backup"
  # The same programs under two names: what is tested is which folder is there, and which one runs.
  # The sandbox runs in Podman where it is there, from the image of its version; an update removes the others.
  image="$(have podman && podman image inspect --format '{{.Id}}' "$SERVER_IMAGE:$TAG" 2>/dev/null || true)"
  image_of() { [ -z "$image" ] || podman tag "$image" "$SERVER_IMAGE:$1"; }
  image_of 99.0.1
  release=(--bundle "$tmp/release/bragnan-deploy-$TAG.tar.gz" --folder "$FOLDER" --pull missing --yes)
  "$dir/install.sh" update "${release[@]}" --version 99.0.1 >"$log" 2>&1
  sed -i 's/^BACKUP_AGE_RECIPIENT=.*/BACKUP_AGE_RECIPIENT=/' "$dir/.env"
  "$dir/install.sh" backup >"$log" 2>&1
  first="$(find "$dir/backups" -name "bragnan-*.tar" | sort | tail -n 1)"
  image_of 99.0.2
  "$dir/install.sh" update "${release[@]}" --version 99.0.2 --no-backup >"$log" 2>&1
  check "the folder of the version before is removed" test "$(ls "$dir/versions")" = 99.0.2
  psql "UPDATE users SET display_name = 'Of the later version'"
  check "without its folder nothing starts to change" bash -c \
    "! '$dir/install.sh' restore '$first' --with-version ${release[*]:0:2} --folder '$tmp/nowhere.tar.gz' --yes >'$log' 2>&1"
  check "the later version still runs" test "$(psql "SELECT display_name FROM users")" = "Of the later version"
  image_of 99.0.1
  "$dir/install.sh" restore "$first" --with-version "${release[@]}" >"$log" 2>&1
  check "it says which version runs again" grep -q "runs 99.0.1 again" "$log"
  check "its folder is there, alone" test "$(ls "$dir/versions")" = 99.0.1
  check "the data is the backup's" test "$(psql "SELECT display_name FROM users")" = Ada
  check "the web app answers" curl -fsS -o /dev/null "$url/login"
  sed -i "s/^BACKUP_AGE_RECIPIENT=.*/BACKUP_AGE_RECIPIENT=$recipient/" "$dir/.env"
fi

step "status"
"$dir/install.sh" status >"$log" 2>&1 || true
check "status lists the services" grep -q "api" "$log"

step "uninstall keeps the data"
"$dir/install.sh" uninstall --yes >"$log" 2>&1
check "nothing is left to run" test -z "$(there)"
if without_containers; then
  check "and no container of the optional parts" test -z "$(podman ps -aq --filter "label=com.docker.compose.project=$project")"
fi
check "the database is kept" kept_database
check "it says how to delete the data, without doing it" grep -q "$delete" "$log"

step "install again on the kept data"
"$dir/install.sh" install --yes "${admin[@]}" --admin-password-file "$tmp/password" >"$log" 2>&1
check "the instance is already set up: no second administrator" grep -q "an administrator account exists already" "$log"
check "the user is still there" test "$(psql "SELECT display_name FROM users")" = Ada

echo
c_ok "installer test passed"
