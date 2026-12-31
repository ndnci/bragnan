#!/bin/bash
# shellcheck shell=bash
# PostgreSQL of an install without containers (ADR-0262), as its own account: on the first start only, a cluster with the
# roles and the extensions of Bragnan (01-roles.sh, the same script as with Docker); then the server.
# BRAGNAN_ADDRESS is its address on the loopback, BRAGNAN_DB_OWNER_PASSWORD the password of the owner of the database.
set -euo pipefail
PGBIN=/usr/lib/postgresql/17/bin
DATA=/var/lib/postgresql/data
SOCKETS=/run/postgresql

# A first start that was cut leaves a folder without its last file: it is begun again.
if [ ! -e "$DATA/bragnan-ready" ] && [ ! -s "$DATA/postmaster.opts" ]; then
  find "$DATA" -mindepth 1 -delete
  "$PGBIN/initdb" -D "$DATA" --encoding=UTF8 --locale=C.UTF-8 \
    --auth-local=peer --auth-host=scram-sha-256 --username=postgres >/dev/null
  "$PGBIN/pg_ctl" -D "$DATA" -w -s -o "-c listen_addresses='' -c unix_socket_directories=$SOCKETS" start
  PGHOST="$SOCKETS" POSTGRES_USER=postgres POSTGRES_DB=postgres PATH="$PGBIN:$PATH" \
    bash /usr/local/share/bragnan/01-roles.sh >/dev/null
  "$PGBIN/pg_ctl" -D "$DATA" -w -s stop
  touch "$DATA/bragnan-ready"
fi
unset BRAGNAN_DB_OWNER_PASSWORD POSTGRES_PASSWORD
exec "$PGBIN/postgres" -D "$DATA" -c "listen_addresses=$BRAGNAN_ADDRESS" -c "unix_socket_directories=$SOCKETS" \
  -c logging_collector=off
