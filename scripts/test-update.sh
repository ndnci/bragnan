#!/usr/bin/env bash
# Updates a real older version to this one, in one go (ADR-0229): installs the published release FROM with its own
# files and images, puts things in it, then updates it with the installer of this checkout and the images
# bragnan-server:dev, bragnan-web:dev and bragnan-manager:dev (SERVER_IMAGE, WEB_IMAGE and TAG choose others).
#
#   1. to a version that changes the database and then does not start: the older one runs again with everything in it;
#   2. to this version: everything is still there, and the database is the same as in a new installation;
#   3. back to the older one, with the backup made before the update: the only way once the database has changed.
#
# FROM is the version five before the newest of CHANGELOG.md, unless it is given: somebody who does not update every
# week goes past several at once. It works in a temporary directory, under a project name of its own, and removes what
# it created at the end, images of FROM included when they were not there before.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
under_guard -- "$@"
cd "$BRAGNAN_ROOT"

SERVER_IMAGE="${SERVER_IMAGE:-bragnan-server}"
WEB_IMAGE="${WEB_IMAGE:-bragnan-web}"
TAG="${TAG:-dev}"
RELEASES="${RELEASES:-https://github.com/ndnci/bragnan/releases/download}"
FROM="${FROM:-$(sed -nE 's/^## ([0-9]+\.[0-9]+\.[0-9]+) .*/\1/p' CHANGELOG.md | sed -n 6p)}"
[ -n "$FROM" ] || die "CHANGELOG.md names no version to start from: give FROM"
manager_image="bragnan-manager"
case "$SERVER_IMAGE" in */*) manager_image="${SERVER_IMAGE%/*}/bragnan-manager" ;; esac
for img in "$SERVER_IMAGE:$TAG" "$WEB_IMAGE:$TAG" "$manager_image:$TAG"; do
  docker image inspect "$img" >/dev/null 2>&1 || die "image $img is missing: build it first (deploy/docker/)"
done

tmp="$(mktemp -d)"
dir="$tmp/bragnan"
project="bragnan-up-$$"
broken="broken-$$"
manager_here=""
log="$tmp/out.log"
images_before="$(docker image ls --format '{{.Repository}}:{{.Tag}}')"
step() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
check() { # description, then the test
  local what="$1"
  shift
  if "$@"; then c_ok "$what"; else die "FAILED: $what"; fi
}

cleanup() {
  local status=$? ref
  if [ "$status" -ne 0 ] && [ -f "$log" ]; then
    echo "--- last installer output ---" >&2
    tail -n 60 "$log" >&2 || true
    if [ -f "$dir/compose.yml" ]; then (cd "$dir" && docker compose logs --tail 60 api worker 2>&1 | tail -n 80 >&2) || true; fi
  fi
  if [ -f "$dir/compose.yml" ]; then (cd "$dir" && docker compose down -v --remove-orphans >/dev/null 2>&1) || true; fi
  for ref in $(docker volume ls -q --filter "label=com.docker.compose.project=$project"); do
    docker volume rm -f "$ref" >/dev/null 2>&1 || true
  done
  while IFS= read -r ref; do
    case "$ref" in
      *bragnan-*:"$FROM" | *bragnan-*:"$broken" | "$manager_here:$TAG") grep -qxF "$ref" <<<"$images_before" || docker image rm "$ref" >/dev/null 2>&1 || true ;;
    esac
  done < <(docker image ls --format '{{.Repository}}:{{.Tag}}')
  rm -rf "$tmp"
  exit "$status"
}
trap cleanup EXIT

port="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')"
url="http://127.0.0.1:$port"
password='correct horse battery staple 42'
compose() { (cd "$dir" && docker compose "$@"); }
psql() { compose exec -T postgres psql -U postgres -d bragnan -tAq -c "$1"; }
field() { # path.to.a.value, of the JSON on stdin
  python3 -c 'import json, sys
v = json.load(sys.stdin)
for k in sys.argv[1].split("."):
    v = v[k]
print(v)' "$1"
}
token=""
sign_in() {
  token="$(curl -fsS -H 'Content-Type: application/json' \
    -d "{\"email\":\"ada@example.org\",\"password\":\"$password\",\"client\":\"cli\"}" "$url/api/v1/auth/login" | field token)"
}
api() { # method path [body] [type]
  curl -fsS -X "$1" -H "Authorization: Bearer $token" -H "Content-Type: ${4:-application/json}" \
    ${3:+--data-binary "$3"} "$url/api/v1$2"
}
says() { grep -qF "$1" <<<"$2"; } # words, text
# Emptied by the server itself, at any moment: work that is over, sign-ins that ended (a used setup token), what was held for
# a request, the marks of a server that suffered. None holds anything of a person.
own="'jobs', 'maintenance', 'bootstrap_tokens', 'budget_reservations', 'oauth_attempts', 'host_strain', 'tries', 'trace_cursor'"
# How many rows each table has, but for those.
rows() {
  psql "SELECT format('SELECT %L, count(*) FROM %I;', tablename, tablename) FROM pg_tables
        WHERE schemaname = 'public' AND tablename NOT IN ($own) ORDER BY 1" |
    compose exec -T postgres psql -U postgres -d bragnan -tAq -F ' '
}
version_running() { api GET /instance/state | field version; }
is_all_there() {
  sign_in
  check "the same password signs in" test -n "$token"
  check "the task is there" says "Water the plants" "$(api GET /tasks)"
  check "so is what is remembered" says "Ada prefers tea" "$(api GET /memory/items)"
  check "the file opens" test "$(api GET "/files/$file/content")" = "What was written before the update"
  check "the vault opens its secret" says "kept-through-updates" "$(api POST "/vault/items/$secret/reveal" '{"purpose":"reveal"}')"
}

step "install $FROM, as it was published"
name="bragnan-deploy-$FROM.tar.gz"
mkdir -p "$tmp/from"
for f in "$name" SHA256SUMS; do
  curl -fsSL --retry 5 --retry-all-errors --max-time 120 -o "$tmp/from/$f" "$RELEASES/v$FROM/$f"
done
check "its files are those of the release" bash -c "cd '$tmp/from' && grep -E ' [*]?$name\$' SHA256SUMS | sha256sum -c --quiet -"
tar -C "$tmp/from" -xzf "$tmp/from/$name"
printf '%s\n' "$password" >"$tmp/password"
"$tmp/from/bragnan-deploy-$FROM/install.sh" install --dir "$dir" --project "$project" --http-port "$port" --url "$url" \
  --version "$FROM" --yes --no-search --no-sandbox --no-count \
  --admin-email ada@example.org --admin-name Ada --admin-password-file "$tmp/password" >"$log" 2>&1
sign_in
check "it runs $FROM" test "$(version_running)" = "$FROM"

step "what somebody has in it"
api POST /tasks '{"title":"Water the plants"}' >/dev/null
api POST /memory/items '{"content":"Ada prefers tea"}' >/dev/null
file="$(api POST '/files/upload?name=before.txt' 'What was written before the update' application/octet-stream | field id)"
secret="$(api POST /vault/items '{"kind":"login","name":"Library","fields":{"username":"ada","password":"kept-through-updates"}}' | field id)"
is_all_there
migrations="$(psql "SELECT count(*) FROM _sqlx_migrations")"
rows >"$tmp/rows"
env_before="$(sha256sum <"$dir/.env")"
images_of_from=(--server-image "$(sed -n 's/^BRAGNAN_SERVER_IMAGE=//p' "$dir/.env")" --web-image "$(sed -n 's/^BRAGNAN_WEB_IMAGE=//p' "$dir/.env")")
# An update keeps the name of the manager's image that the installation has: the one to test takes that name.
manager_here="$(sed -n 's/^BRAGNAN_MANAGER_IMAGE=//p' "$dir/.env")"
check "the installation names its manager's image" test -n "$manager_here"
docker tag "$manager_image:$TAG" "$manager_here:$TAG"

# The files of this checkout, as a release has them, given to the installer that is there: it hands over to the new one.
update_to() { # version
  local folder="$tmp/release/bragnan-deploy-$1"
  mkdir -p "$folder"
  cp -R deploy/compose/compose.yml deploy/compose/Caddyfile deploy/compose/initdb deploy/install/install.sh "$folder/"
  # The one that fails also has a service that the version before does not know.
  [ "$1" != "$broken" ] || sed -i "s|^services:\$|&\n  added:\n    image: $SERVER_IMAGE:$TAG\n    command: [\"sleep\", \"infinity\"]\n    restart: unless-stopped\n    healthcheck: { disable: true }|" "$folder/compose.yml"
  tar -C "$tmp/release" -czf "$folder.tar.gz" "bragnan-deploy-$1"
  "$dir/install.sh" update --bundle "$folder.tar.gz" --sha256 "$(sha256sum "$folder.tar.gz" | cut -d' ' -f1)" --version "$1" \
    --server-image "$SERVER_IMAGE" --web-image "$WEB_IMAGE" --pull missing --yes >"$log" 2>&1
}

step "a version that changes the database and does not start"
printf 'FROM %s\nCMD ["sh", "-c", "bragnan db migrate && exit 1"]\n' "$SERVER_IMAGE:$TAG" |
  docker build -q -t "$SERVER_IMAGE:$broken" - >/dev/null
docker tag "$WEB_IMAGE:$TAG" "$WEB_IMAGE:$broken"
docker tag "$manager_image:$TAG" "$manager_here:$broken"
if update_to "$broken"; then die "FAILED: an update to a version that does not start is said to have worked"; fi
check "it says that $FROM runs again" grep -q "$broken did not start here, so $FROM runs again with your data" "$log"
check "the database had changed, and was put back" grep -q "the database as the new version left it is kept as" "$log"
check "the service that only the newer version had is gone" test -z "$(docker ps -aq --filter "label=com.docker.compose.project=$project" --filter label=com.docker.compose.service=added)"
check "the settings are those of before" test "$(sha256sum <"$dir/.env")" = "$env_before"
check "the database is the one of $FROM" test "$(psql "SELECT count(*) FROM _sqlx_migrations")" = "$migrations"
is_all_there
check "$FROM answers" test "$(version_running)" = "$FROM"

step "from $FROM to this version, in one go"
backups="$(find "$dir/backups" -name '*.sha256' | wc -l)"
update_to "$TAG" || die "FAILED: the update from $FROM"
check "a backup was made first" test "$(find "$dir/backups" -name '*.sha256' | wc -l)" -gt "$backups"
before_update="$(find "$dir/backups" -name 'bragnan-*.tar' | sort | tail -n 1)"
is_all_there
check "another version answers" test "$(version_running)" != "$FROM"
rows >"$tmp/rows-after"
lost="$(awk 'NR == FNR { now[$1] = $2; next } ($1 in now) && now[$1] < $2 { print $1 ": " $2 " rows, now " now[$1] }' "$tmp/rows-after" "$tmp/rows")"
check "no table lost a row${lost:+ ($lost)}" test -z "$lost"

# An instance that is updated runs the migrations in another order than a new one when their numbers do not follow.
step "the database is the one of a new installation"
compose exec -T postgres psql -U postgres -q -c "CREATE DATABASE bragnan_new OWNER bragnan_owner"
compose exec -T postgres psql -U postgres -q -d bragnan_new -c "ALTER SCHEMA public OWNER TO bragnan_owner"
# shellcheck disable=SC2016 # read in the container
compose run --rm -T --no-deps --entrypoint sh api \
  -c 'DATABASE_URL="${DATABASE_URL%/*}/bragnan_new" exec bragnan db migrate' >"$log" 2>&1
# Both are written down and read again first: PostgreSQL then writes the same rule in one way, whether the database was
# restored or not. The order of the columns of a table may differ: nothing reads them by their place. The owner of the
# schema is written in another way after a restore, and is the same.
schema() { # database
  compose exec -T postgres psql -U postgres -q -c "CREATE DATABASE $1_again OWNER bragnan_owner"
  compose exec -T postgres sh -c "pg_dump -U postgres -s -d $1 | psql -U postgres -q -v ON_ERROR_STOP=1 -d $1_again >/dev/null"
  compose exec -T postgres pg_dump -U postgres -s -d "$1_again" |
    grep -vE '^(--|$|\\(un)?restrict|ALTER SCHEMA public OWNER)' | sed 's/,$//' | LC_ALL=C sort
}
schema bragnan >"$tmp/updated.sql"
schema bragnan_new >"$tmp/new.sql"
check "it has tables" grep -q 'CREATE TABLE public.users' "$tmp/new.sql"
if ! diff "$tmp/new.sql" "$tmp/updated.sql" >"$tmp/differs"; then
  head -n 60 "$tmp/differs" >&2
  die "FAILED: the database differs (< new installation, > updated from $FROM): scripts/check-migrations.sh says how to number a migration"
fi
c_ok "nothing differs"

step "back to $FROM, with the backup made before the update"
api POST /tasks '{"title":"Written after the update"}' >/dev/null
env_after="$(sha256sum <"$dir/.env")"
back() { "$dir/install.sh" restore "$before_update" --with-version --bundle "$tmp/from/$name" --yes "$@" >"$log" 2>&1; }
if back --server-image "bragnan-nowhere-$$/server"; then die "FAILED: going back without the images is said to have worked"; fi
check "without its images nothing starts to change" grep -q "could not download $FROM; nothing was changed" "$log"
# The image of the web app in place of the server's: nothing of the server starts with it.
docker tag "$WEB_IMAGE:$TAG" "bragnan-stopped-$$:$FROM"
if back --server-image "bragnan-stopped-$$" "${images_of_from[@]:2}" --pull missing; then
  die "FAILED: going back to a version that does not start is said to have worked"
fi
check "a version that does not start gives back what was there" grep -q "your data is back as it was before, with $TAG" "$log"
check "the settings too" test "$(sha256sum <"$dir/.env")" = "$env_after"
sign_in
check "with what was written since" says "Written after the update" "$(api GET /tasks)"
back "${images_of_from[@]}" ||
  die "FAILED: going back to $FROM"
check "it says which version runs again" grep -q "runs $FROM again" "$log"
check "the settings name it" grep -qx "BRAGNAN_VERSION=$FROM" "$dir/.env"
check "its own files are back" cmp -s "$tmp/from/bragnan-deploy-$FROM/compose.yml" "$dir/compose.yml"
check "and its installer" cmp -s "$tmp/from/bragnan-deploy-$FROM/install.sh" "$dir/install.sh"
is_all_there
check "$FROM answers" test "$(version_running)" = "$FROM"
check "what came after the backup is not there" bash -c "! grep -q 'Written after the update' <<<'$(api GET /tasks | tr -d "'")'"
check "it is in the backup made before going back" grep -q "before the restore" "$log"
check "the database is the one of $FROM" test "$(psql "SELECT count(*) FROM _sqlx_migrations")" = "$migrations"

echo
c_ok "update test passed ($FROM to $TAG)"
