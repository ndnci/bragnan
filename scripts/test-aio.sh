#!/usr/bin/env bash
# End-to-end test of the all-in-one image (deploy/docker/all-in-one.Dockerfile), built by
# `make docker-build` (bragnan:dev; IMAGE chooses another). On this machine's Docker, under names
# of its own, it goes through:
#   first start (welcome box, setup link), the first administrator from the console, sign-in,
#   a restart (same vault key, still signed in), a plain and an encrypted backup, a restore
#   (the data written after the backup is gone), and the refusal of a second administrator.
# At the end it removes its container and its volume.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
under_guard -- "$@"
cd "$BRAGNAN_ROOT"

IMAGE="${IMAGE:-bragnan:dev}"
docker image inspect "$IMAGE" >/dev/null 2>&1 || die "image $IMAGE is missing: run make docker-build first"
name="bragnan-aio-test-$$"
volume="$name-data"
port="${PORT:-$((20000 + RANDOM % 20000))}"
base="http://127.0.0.1:$port"
jar="$(mktemp)"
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
cleanup() {
  local status=$?
  if [ "$status" -ne 0 ]; then
    echo "--- last container output ---" >&2
    docker logs --tail 60 "$name" 2>&1 | tail -n 60 >&2 || true
  fi
  docker rm -f "$name" >/dev/null 2>&1 || true
  docker volume rm -f "$volume" >/dev/null 2>&1 || true
  rm -f "$jar"
  exit "$status"
}
trap cleanup EXIT

wait_healthy() {
  local state
  for _ in $(seq 1 120); do
    state="$(docker inspect --format '{{.State.Health.Status}}' "$name" 2>/dev/null || echo gone)"
    # Docker's health status lags behind a restart inside the container: ask the server as well.
    [ "$state" = healthy ] && [ "$(curl -s -o /dev/null -w '%{http_code}' "$base/readyz")" = 200 ] && return 0
    [ "$state" = gone ] && return 1
    sleep 2
  done
  return 1
}
sign_in() { # → HTTP status of the sign-in
  curl -s -o /dev/null -w '%{http_code}' -c "$jar" -H 'Content-Type: application/json' -H "Origin: http://localhost:$port" \
    -d '{"email":"owner@example.test","password":"correct horse battery staple"}' "$base/api/v1/auth/login"
}
me() { curl -s -o /dev/null -w '%{http_code}' -b "$jar" "$base/api/v1/me"; }

step "First start"
docker run -d --name "$name" -p "127.0.0.1:$port:3000" -v "$volume:/data" \
  -e BRAGNAN_PUBLIC_URL="http://localhost:$port" "$IMAGE" >/dev/null
check "the container becomes healthy" wait_healthy
for _ in $(seq 1 30); do grep -q 'Bragnan is ready' <<<"$(docker logs "$name" 2>&1)" && break; sleep 1; done
check "the log shows where Bragnan is and a setup link" \
  bash -c "docker logs '$name' 2>&1 | grep -q 'Bragnan is ready: http://localhost:$port' && docker logs '$name' 2>&1 | grep -q '/setup#token=bgb_'"
check "the login page answers" bash -c "curl -sf -o /dev/null '$base/login'"
key_before="$(docker exec "$name" cat /data/secrets/master.key)"
check "the vault key and the database password are root's or the server's only" \
  bash -c "[ \"\$(docker exec '$name' stat -c '%a %U' /data/secrets/master.key /data/secrets/db-owner.password | tr '\n' ' ')\" = '600 bragnan 600 root ' ]"
# 5432 is 1538 in /proc/net/tcp; 00000000 would be every address.
check "the database listens on the loopback only" bash -c \
  "docker exec '$name' cat /proc/net/tcp | grep -q ' 0100007F:1538 ' && ! docker exec '$name' cat /proc/net/tcp | grep -q ' 00000000:1538 '"

step "First administrator from the console"
check "a weak password is refused with a reason" bash -c \
  "printf 'short\n' | docker exec -i '$name' bragnan admin create --email owner@example.test --name Owner --password-stdin 2>&1 | grep -q '12 characters'"
check "the administrator is created" bash -c \
  "printf 'correct horse battery staple\n' | docker exec -i '$name' bragnan admin create --email owner@example.test --name Owner --password-stdin | grep -q 'Administrator created'"
check "they can sign in" test "$(sign_in)" = 200
check "their session works" test "$(me)" = 200
check "a second administrator cannot be created this way" bash -c \
  "! printf 'correct horse battery staple\n' | docker exec -i '$name' bragnan admin create --email other@example.test --name Other --password-stdin >/dev/null 2>&1"

step "Restart"
docker restart "$name" >/dev/null
check "healthy again" wait_healthy
check "the vault key did not change" test "$(docker exec "$name" cat /data/secrets/master.key)" = "$key_before"
check "the session still works" test "$(me)" = 200

step "Backups"
check "a plain backup is written" bash -c "docker exec '$name' bragnan-backup | grep -q 'backup written: /data/backups/bragnan-.*\.tar '"
plain="$(docker exec "$name" sh -c 'ls -t /data/backups/*.tar | head -1')"
check "the plain backup leaves the vault key out" bash -c "! docker exec '$name' tar -tf '$plain' | grep -q master.key"
docker exec "$name" sh -c 'age-keygen -o /data/backups/test-identity.txt 2>/dev/null'
recipient="$(docker exec "$name" sh -c "grep -o 'age1[0-9a-z]*' /data/backups/test-identity.txt")"
check "an encrypted backup is written" bash -c \
  "docker exec -e BACKUP_AGE_RECIPIENT='$recipient' '$name' bragnan-backup | grep -q 'backup written: /data/backups/bragnan-.*\.tar\.age '"
encrypted="$(docker exec "$name" sh -c 'ls -t /data/backups/*.tar.age | head -1')"

step "Restore"
token_name="after-backup-$$"
check "data written after the backup (an API token)" bash -c \
  "docker exec '$name' bragnan token create --email owner@example.test --name '$token_name' --access read >/dev/null"
check "the encrypted backup restores" bash -c \
  "docker exec '$name' bragnan-restore '$encrypted' --identity /data/backups/test-identity.txt --yes | grep -q 'database restored'"
check "healthy after the restore" wait_healthy
check "signing in still works (the restored account)" test "$(sign_in)" = 200
check "what was written after the backup is gone" bash -c \
  "! docker exec '$name' bragnan token list --email owner@example.test | grep -q '$token_name'"
check "the previous database is kept aside" bash -c \
  "docker exec -u postgres '$name' psql -h /run/postgresql -At -c \"SELECT count(*) FROM pg_database WHERE datname LIKE 'bragnan_before_restore_%'\" | grep -qx 1"
check "the plain backup restores too" bash -c "docker exec '$name' bragnan-restore '$plain' --yes | grep -q 'database restored'"
check "healthy after the second restore" wait_healthy

printf '\n\033[32mall-in-one image: all checks passed\033[0m\n'
