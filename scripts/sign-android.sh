#!/usr/bin/env bash
# Signs an APK, in its place, with the key of the phone app (ADR-0246), and checks that it is that key: Android
# never updates an app with one signed by another.
#
#   KEYSTORE=<PKCS #12, in Base64> PASSWORD=<its password> scripts/sign-android.sh path/to/app.apk
#
# apps/mobile/android-certificate.sha256 has the fingerprint of the certificate. A build of your own, with a key of
# your own, writes its own there. The Android SDK (ANDROID_HOME) has the tool that signs.
set -euo pipefail
. "$(dirname "$0")/lib.sh"

apk="${1:-}"
[ -f "$apk" ] || die "usage: $0 path/to/app.apk"
[ -n "${KEYSTORE:-}" ] && [ -n "${PASSWORD:-}" ] || die "KEYSTORE and PASSWORD are not set: the app has no key to be signed with"
tool="$(find "${ANDROID_HOME:?}/build-tools" -name apksigner -type f | sort -V | tail -n 1)"
[ -n "$tool" ] || die "no apksigner in $ANDROID_HOME/build-tools"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
(umask 077 && base64 -d <<<"$KEYSTORE" >"$work/key.p12")
export PASSWORD
"$tool" sign --ks "$work/key.p12" --ks-type PKCS12 --ks-key-alias bragnan --ks-pass env:PASSWORD \
  --out "$work/signed.apk" "$apk"
found="$("$tool" verify --print-certs "$work/signed.apk" | sed -n 's/^.*certificate SHA-256 digest: //p' | sort -u)"
wanted="$(cat "$BRAGNAN_ROOT/apps/mobile/android-certificate.sha256")"
[ "$found" = "$wanted" ] || die "signed by $found, and the app is signed by $wanted"
mv "$work/signed.apk" "$apk"
c_ok "$apk is signed by $found"
