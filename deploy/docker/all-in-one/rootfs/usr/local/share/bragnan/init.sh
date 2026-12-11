#!/command/with-contenv bash
# shellcheck shell=bash
# First step of every start of the all-in-one image (as root, before any service):
#   - the folders of /data, owned by the user of each service;
#   - the vault master key (from BRAGNAN_MASTER_KEY on the first start, random otherwise; the
#     file wins afterwards) and the database password, both kept in /data/secrets;
#   - on the first start only, a PostgreSQL cluster with the Bragnan roles and extensions
#     (deploy/compose/initdb/01-roles.sh, the same script as the Compose install);
#   - `api` resolving to this container, which is where the web server's proxy sends /api.
set -euo pipefail
PGBIN=/usr/lib/postgresql/17/bin
DATA=/data

install -d -m 755 "$DATA"
install -d -m 700 -o postgres -g postgres "$DATA/postgres"
install -d -m 750 -o bragnan -g bragnan "$DATA/objects"
install -d -m 711 "$DATA/secrets"
install -d -m 700 "$DATA/backups"
install -d -m 2775 -o postgres -g postgres /run/postgresql

key="$DATA/secrets/master.key"
if [ ! -s "$key" ]; then
  umask 077
  if [ -n "${BRAGNAN_MASTER_KEY:-}" ]; then
    printf '%s\n' "$BRAGNAN_MASTER_KEY" >"$key"
  else
    head -c 32 /dev/urandom | base64 >"$key"
  fi
  echo "bragnan: vault master key created in $key; keep a copy somewhere safe (bragnan-backup includes it when encrypted)"
fi
chown bragnan:bragnan "$key"
chmod 600 "$key"

dbpw="$DATA/secrets/db-owner.password"
if [ ! -s "$dbpw" ]; then
  umask 077
  head -c 48 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | head -c 40 >"$dbpw"
fi
chown root:root "$dbpw"
chmod 600 "$dbpw"

if [ ! -s "$DATA/postgres/PG_VERSION" ]; then
  echo "bragnan: creating the database (first start)"
  s6-setuidgid postgres "$PGBIN/initdb" -D "$DATA/postgres" --encoding=UTF8 --locale=C.UTF-8 \
    --auth-local=peer --auth-host=scram-sha-256 --username=postgres >/dev/null
  s6-setuidgid postgres "$PGBIN/pg_ctl" -D "$DATA/postgres" -w -s \
    -o "-c listen_addresses='' -c unix_socket_directories=/run/postgresql" start
  if ! s6-setuidgid postgres env PGHOST=/run/postgresql POSTGRES_USER=postgres POSTGRES_DB=postgres \
    BRAGNAN_DB_OWNER_PASSWORD="$(cat "$dbpw")" bash /usr/local/share/bragnan/01-roles.sh >/dev/null; then
    s6-setuidgid postgres "$PGBIN/pg_ctl" -D "$DATA/postgres" -w -s stop || true
    echo "bragnan: the database roles could not be created" >&2
    exit 1
  fi
  s6-setuidgid postgres "$PGBIN/pg_ctl" -D "$DATA/postgres" -w -s stop
fi

# The web server was built to reach the API at http://api:8080 (as in the Compose install).
if ! grep -qE '^[^#]*[[:space:]]api([[:space:]]|$)' /etc/hosts; then
  if ! printf '127.0.0.1\tapi\n' >>/etc/hosts 2>/dev/null; then
    echo "bragnan: /etc/hosts is read-only here; start the container with --add-host api:127.0.0.1" >&2
    exit 1
  fi
fi
