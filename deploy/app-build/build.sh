#!/bin/sh
# The build steps of an app (ADR-0032), run by bragnan-run under its time limit, in /work/crate.
# Exit status: 0 built, 2 does not compile, 3 tests failed, 4 module not built.
set -u
cd /work/crate || exit 70
if ! cargo test --locked --offline --no-run >/work/out/build.log 2>&1; then
  tail -c 60000 /work/out/build.log >&2
  exit 2
fi
if ! cargo test --locked --offline -- --color never >/work/out/test.log 2>&1; then
  tail -c 60000 /work/out/test.log
  exit 3
fi
tail -c 20000 /work/out/test.log
if ! cargo build --locked --offline --release --target wasm32-unknown-unknown >>/work/out/build.log 2>&1; then
  tail -c 60000 /work/out/build.log >&2
  exit 4
fi
cp /work/target/wasm32-unknown-unknown/release/app.wasm /work/out/app.wasm
