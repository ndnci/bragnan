#!/usr/bin/env bash
# Creates the two Bragnan roles on first database initialisation (see ADR-0003).
#  - bragnan_owner: owns the schema, runs migrations, used by explicit system paths.
#  - bragnan_app:   NOLOGIN role without BYPASSRLS; every request transaction does SET LOCAL ROLE bragnan_app.
# Passwords come from the environment; nothing is hardcoded.
set -euo pipefail
: "${BRAGNAN_DB_OWNER_PASSWORD:?BRAGNAN_DB_OWNER_PASSWORD must be set}"
psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" \
  -v owner_pw="$BRAGNAN_DB_OWNER_PASSWORD" <<'SQL'
SELECT 'CREATE ROLE bragnan_owner LOGIN CREATEDB' WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'bragnan_owner') \gexec
ALTER ROLE bragnan_owner PASSWORD :'owner_pw';
SELECT 'CREATE ROLE bragnan_app NOLOGIN NOBYPASSRLS' WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'bragnan_app') \gexec
GRANT bragnan_app TO bragnan_owner;
-- Extensions need superuser: install them in template1 so every database created later
-- (the main one and per-test databases) already has them.
\connect template1
CREATE EXTENSION IF NOT EXISTS vector;
CREATE EXTENSION IF NOT EXISTS pgcrypto;
CREATE EXTENSION IF NOT EXISTS citext;
\connect postgres
CREATE DATABASE bragnan OWNER bragnan_owner;
\connect bragnan
CREATE EXTENSION IF NOT EXISTS vector;
CREATE EXTENSION IF NOT EXISTS pgcrypto;
CREATE EXTENSION IF NOT EXISTS citext;
ALTER SCHEMA public OWNER TO bragnan_owner;
SQL
