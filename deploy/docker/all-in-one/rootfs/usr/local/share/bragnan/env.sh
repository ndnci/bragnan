# shellcheck shell=bash
# Sourced (as root) by the API, the worker and the `bragnan` command: the database address,
# with the password that the first start wrote in /data/secrets.
DATABASE_URL="postgres://bragnan_owner:$(cat /data/secrets/db-owner.password)@127.0.0.1:5432/bragnan"
export DATABASE_URL
