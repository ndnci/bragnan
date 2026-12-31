#!/bin/sh
# Installs the Rust toolchain of rust-toolchain.toml. A runner sometimes cannot reach static.rust-lang.org for half a
# minute (a Mac on 2026-12-31), and the jobs beside it are cancelled with it: four tries within five minutes, then the
# failure is real. What came is kept.
#
#   sh .github/scripts/toolchain.sh      TOOLCHAIN_WAITS="0 0" waits otherwise, for the tests
set -eu

rustup toolchain install && exit 0
for wait in ${TOOLCHAIN_WAITS:-20 60 180}; do
  echo "Rust did not come: once more in $wait seconds" >&2
  sleep "$wait"
  rustup toolchain install && exit 0
done
exit 1
