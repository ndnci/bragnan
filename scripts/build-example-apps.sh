#!/usr/bin/env bash
# Builds the example apps for WebAssembly and packages them into examples/apps/dist. JavaScript
# apps (shopping) need no build: their folder is packaged as it is.
# Signs them when BRAGNAN_APP_KEY_FILE points at a key from `bragnan app keygen`.
set -euo pipefail
# shellcheck source=scripts/lib.sh
. "$(dirname "$0")/lib.sh"

CARGO="$(host_cargo)"
[ -n "$CARGO" ] || die "building apps needs a native Rust toolchain (rustup) and a C compiler"
cd "$BRAGNAN_ROOT/examples/apps"
"$CARGO" build --release --locked --target wasm32-unknown-unknown
mkdir -p dist
key=()
if [ -n "${BRAGNAN_APP_KEY_FILE:-}" ]; then key=(--key "$BRAGNAN_APP_KEY_FILE"); fi
for app in weather habits; do
  cp "target/wasm32-unknown-unknown/release/bragnan_app_${app}.wasm" "$app/app/app.wasm"
  if [ -f "$app/app/ui/index.html" ]; then cp "$BRAGNAN_ROOT/sdk/js/bragnan-app.js" "$app/app/ui/"; fi
  "$CARGO" run -q --manifest-path "$BRAGNAN_ROOT/Cargo.toml" -p bragnan-cli --bin bragnan -- \
    app package "$app/app" --out "dist/$app.bragnan" "${key[@]}"
done
"$CARGO" run -q --manifest-path "$BRAGNAN_ROOT/Cargo.toml" -p bragnan-cli --bin bragnan -- \
  app package shopping --out dist/shopping.bragnan "${key[@]}"
c_ok "packages in examples/apps/dist"
