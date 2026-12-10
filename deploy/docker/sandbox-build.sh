#!/bin/sh
# Entry point of the app build image (ADR-0032), with the protocol of the runtime image
# (ADR-0025): a tar archive on standard input into /work, a tar archive of the results on standard
# output (.stdout, .stderr, .exit and out/). The program is the app's src/lib.rs; other modules
# come as in/src/<name>.rs. It compiles the tests, runs them, then builds the WebAssembly module
# into out/app.wasm. Exit status: 0 built, 2 does not compile, 3 tests failed, 4 module not built.
set -u
umask 077
cd /work || exit 70
tar -x -f - --no-same-owner --no-same-permissions -m 2>/dev/null || exit 71
mkdir -p in out
lang=$(cat .lang 2>/dev/null)
limit=$(cat .timeout 2>/dev/null)
case "$limit" in '' | *[!0-9]*) exit 72 ;; esac
[ "$lang" = app ] || exit 72

mkdir -p crate/src tmp .cargo
cp /opt/bragnan-app/template/Cargo.toml /opt/bragnan-app/template/Cargo.lock crate/
cp lib.rs crate/src/lib.rs
for f in in/src/*.rs; do
  [ -f "$f" ] || continue
  name=$(basename "$f")
  [ "$name" = lib.rs ] || cp "$f" "crate/src/$name"
done
cp /opt/bragnan-app/cargo-config.toml .cargo/config.toml
# The dependencies were compiled when the image was built: only the app's own code is.
cp -a /opt/bragnan-app/target /work/target

export CARGO_HOME=/work/.cargo TMPDIR=/work/tmp CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
# The controller sets a minimal PATH; the toolchain is where the Rust image installs it.
export PATH="/usr/local/cargo/bin:$PATH" RUSTUP_HOME="${RUSTUP_HOME:-/usr/local/rustup}"
start=$(date +%s)
# TERM at the limit, KILL two seconds later for a build that ignores it.
timeout -k 2 "$limit" /bin/sh /usr/local/lib/bragnan/app-build.sh </dev/null >.stdout 2>.stderr
code=$?
end=$(date +%s)
if [ "$code" -eq 124 ] || { [ "$code" -ge 128 ] && [ $((end - start)) -ge "$limit" ]; }; then
  code=124
fi
echo "$code" >.exit
rm -rf /work/target
exec tar -c -f - .stdout .stderr .exit out
