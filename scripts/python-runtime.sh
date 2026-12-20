#!/usr/bin/env bash
# Builds the Python app runtime (runtimes/python, ADR-0049) in a pinned image, so that the same
# sources give the same bytes on any machine, and checks them against the SHA-256 the server
# trusts (runtimes/python/SHA256).
#
#   scripts/python-runtime.sh [--out FILE] [--update | --check]
#
#   --out FILE   where to put the module (default target/python-runtime/bragnan-python-runtime.wasm)
#   --update     write the new SHA-256 to runtimes/python/SHA256 instead of failing on a change
#   --check      build nothing: check that the module already there has the pinned SHA-256
#
# Servers download this file from the release and refuse any other bytes, so a change to the
# runtime's sources, lockfile or image needs --update, reviewed with the change.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
case " $* " in *" --check "*) ;; *) under_guard -- "$@" ;; esac
cd "$BRAGNAN_ROOT"

# Rust 1.100.1 (rust-toolchain.toml), amd64: the bytes depend on the compiler, not the machine.
IMAGE="rust:1.100.1-slim-bookworm@sha256:e7e97f5b70b6b2ddad4aa07a235d2cf56863618ea254483aebf9e93fbac6f3bc"
TARGET="wasm32-wasip1"
NAME="bragnan_python_runtime.wasm"

out="target/python-runtime/bragnan-python-runtime.wasm" update=0 check=0
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out="$2"; shift ;;
    --update) update=1 ;;
    --check) check=1 ;;
    *) die "usage: $0 [--out FILE] [--update | --check]" ;;
  esac
  shift
done
[ "$update$check" != 11 ] || die "--update and --check do not go together"
pinned="$(tr -d '[:space:]' <runtimes/python/SHA256 2>/dev/null || true)"
if [ "$check" = 1 ]; then
  [ -f "$out" ] || die "no Python runtime at $out: run $0"
  sum="$(sha256sum "$out" | cut -d' ' -f1)"
  [ "$sum" = "$pinned" ] || die "the SHA-256 of $out is $sum, not the pinned ${pinned:-(none)}: run $0"
  c_ok "Python runtime $out, SHA-256 $sum as pinned"
  exit 0
fi
have docker || die "docker is needed to build the Python runtime"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
# Fixed paths inside the container (/src, /build, /usr/local/cargo) keep the bytes the same; the
# build starts from nothing each time (only downloads are kept), so no stale output gets in.
# RustPython's build script records the time of the last git commit, or of the build when git
# does not answer: a `git` that answers 0 for that keeps it fixed (and fails for the rest, which
# then gets RustPython's fixed defaults).
# shellcheck disable=SC2046 # several flags
docker run --rm $(docker_limits) --platform linux/amd64 \
  -v "$BRAGNAN_ROOT/runtimes/python:/src:ro" \
  -v bragnan-python-runtime-registry:/usr/local/cargo/registry \
  -v "$work:/out" \
  -e CARGO_BUILD_JOBS -e CARGO_INCREMENTAL=0 -e SOURCE_DATE_EPOCH=0 -e TZ=UTC \
  -w /src "$IMAGE" bash -euc "
    printf '#!/bin/sh\ncase \"\$*\" in \"log -1 --format=%%ct\") echo 0 ;; *) exit 1 ;; esac\n' >/usr/local/bin/git
    chmod +x /usr/local/bin/git
    rustup target add $TARGET >/dev/null 2>&1
    cargo build --release --locked --target $TARGET --target-dir /build
    cp /build/$TARGET/release/$NAME /out/$NAME
    chown $(id -u):$(id -g) /out/$NAME"

sum="$(sha256sum "$work/$NAME" | cut -d' ' -f1)"
mkdir -p "$(dirname "$out")"
cp "$work/$NAME" "$out"
if [ "$sum" = "$pinned" ]; then
  c_ok "Python runtime $out ($(du -h "$out" | cut -f1)), SHA-256 $sum as pinned"
elif [ "$update" = 1 ]; then
  echo "$sum" >runtimes/python/SHA256
  c_ok "Python runtime $out, new SHA-256 $sum written to runtimes/python/SHA256"
else
  die "the Python runtime's SHA-256 is $sum, not the pinned ${pinned:-(none)}: if the change is intended, run $0 --update"
fi
