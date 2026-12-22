#!/usr/bin/env bash
# Builds the terminal client (ADR-0113) for a computer, as the file a release publishes:
#
#   scripts/terminal-binary.sh x86_64-unknown-linux-musl [--out DIR]
#
# gives bragnan-terminal-Linux-x86_64.tar.gz, with one program called `bragnan` inside. The end of the
# name is what `uname -s` and `uname -m` say on that computer, so that one command installs it anywhere.
# Releases build all of them on GitHub (.github/workflows/terminal.yml).
set -euo pipefail
. "$(dirname "$0")/lib.sh"
# The guard is for Linux; a Mac has none.
[ "$(uname -s)" != Linux ] || under_guard -- "$@"
cd "$BRAGNAN_ROOT"

target="" out="dist/terminal"
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out="$2"; shift ;;
    -*) die "unknown option $1" ;;
    *) target="$1" ;;
  esac
  shift
done
case "$target" in
  x86_64-unknown-linux-musl) computer=Linux-x86_64 ;;
  aarch64-unknown-linux-musl) computer=Linux-aarch64 ;;
  x86_64-apple-darwin) computer=Darwin-x86_64 ;;
  aarch64-apple-darwin) computer=Darwin-arm64 ;;
  *) die "usage: $0 <x86_64|aarch64>-<unknown-linux-musl|apple-darwin> [--out DIR]" ;;
esac

rustup target add "$target"
cargo build --locked --release -p bragnan-terminal --target "$target"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp "target/$target/release/bragnan-terminal" "$work/bragnan"
chmod 755 "$work/bragnan"
mkdir -p "$out"
tar -C "$work" -czf "$out/bragnan-terminal-$computer.tar.gz" bragnan
c_ok "$out/bragnan-terminal-$computer.tar.gz"
