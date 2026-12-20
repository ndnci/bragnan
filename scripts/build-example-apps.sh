#!/usr/bin/env bash
# Builds the example apps for WebAssembly and packages them into examples/apps/dist. JavaScript
# apps (shopping) need no build: their folder is packaged as it is.
#
#   scripts/build-example-apps.sh [--modules]
#
#   --modules   stop once the WebAssembly modules are in place, without packaging the apps: enough
#               to compile or lint the tests, which include one
#
# Signs them when BRAGNAN_APP_KEY_FILE points at a key from `bragnan app keygen`.
set -euo pipefail
# shellcheck source=scripts/lib.sh
. "$(dirname "$0")/lib.sh"
under_guard -- "$@"

modules_only=0
case "${1:-}" in
  "") ;;
  --modules) modules_only=1 ;;
  *) die "usage: $0 [--modules]" ;;
esac
CARGO="$(host_cargo)"
[ -n "$CARGO" ] || die "building apps needs a native Rust toolchain (rustup) and a C compiler"
cd "$BRAGNAN_ROOT/examples/apps"
"$CARGO" build --release --locked --target wasm32-unknown-unknown
for app in weather habits; do
  cp "target/wasm32-unknown-unknown/release/bragnan_app_${app}.wasm" "$app/app/app.wasm"
done
if [ "$modules_only" = 1 ]; then
  c_ok "WebAssembly modules of the example apps"
  exit 0
fi
mkdir -p dist
key=()
if [ -n "${BRAGNAN_APP_KEY_FILE:-}" ]; then key=(--key "$BRAGNAN_APP_KEY_FILE"); fi
for app in weather habits; do
  if [ -f "$app/app/ui/index.html" ]; then cp "$BRAGNAN_ROOT/sdk/js/bragnan-app.js" "$app/app/ui/"; fi
  "$CARGO" run -q --manifest-path "$BRAGNAN_ROOT/Cargo.toml" -p bragnan-cli --bin bragnan -- \
    app package "$app/app" --out "dist/$app.bragnan" "${key[@]}"
done
"$CARGO" run -q --manifest-path "$BRAGNAN_ROOT/Cargo.toml" -p bragnan-cli --bin bragnan -- \
  app package shopping --out dist/shopping.bragnan "${key[@]}"
c_ok "packages in examples/apps/dist"
