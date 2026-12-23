#!/bin/sh
# The integration tests of one part of the Rust tests job (ci.yml), as `--test NAME` arguments for cargo.
#
#   sh .github/scripts/rust-test-part.sh PART PARTS < NAMES
#
# NAMES has the names of the workspace's integration test programs, one per line; a name that several
# crates have counts once, since `cargo test --workspace --test NAME` runs them all. Every name is in
# one part, and in one only (PART goes from 1 to PARTS). A part without a name is an error: without a
# `--test` argument, cargo would run everything.
#
# The parts are asked of the whole workspace on purpose: Cargo then gives the dependencies the same
# features in each, and one cache serves them all. A crate tested alone gets tokio without what the
# tests of another crate turn on, and compiles everything that uses it once more.
set -eu

part=${1:?usage: rust-test-part.sh PART PARTS < NAMES}
parts=${2:?usage: rust-test-part.sh PART PARTS < NAMES}
if [ "$part" -lt 1 ] || [ "$part" -gt "$parts" ]; then
  echo "part $part is not one of 1 to $parts" >&2
  exit 2
fi

names=$(grep -v '^$' | LC_ALL=C sort -u | awk -v part="$part" -v parts="$parts" 'NR % parts == part % parts')
if [ -z "$names" ]; then
  echo "no integration test in part $part of $parts" >&2
  exit 1
fi
printf '%s\n' "$names" | sed 's/^/--test /'
