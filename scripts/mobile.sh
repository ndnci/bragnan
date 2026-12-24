#!/usr/bin/env bash
# The phone app (apps/mobile) on this computer, in an Android emulator or on a phone with Expo Go.
#
#   scripts/mobile.sh setup     install what is missing of the Android tools (make mobile-setup)
#   scripts/mobile.sh phone     the app on a phone of the same network (make mobile)
#   scripts/mobile.sh android   the app in the emulator, installed and started when needed
#                               (make mobile-android)
#   scripts/mobile.sh try APK   open a build of the app in the emulator, enter its demo, and fail if it
#                               stops; its picture goes to target/mobile-try.png
#   scripts/mobile.sh stop      stop that emulator; what it holds is kept (make mobile-stop)
#   scripts/mobile.sh status    what is installed and what runs
#
# The tools go into ANDROID_HOME (~/Android/Sdk), where Android Studio puts them too: they are shared
# by every checkout and never in the repository. About 8 GB with the emulator's own disk.
# There is no iPhone simulator outside macOS: an iPhone runs the app with Expo Go.
#
# BRAGNAN_PHONE_HOST is this computer's address for the phone, when the one found is not the right
# one; BRAGNAN_WEB_PORT (3000) the instance's port here; MOBILE_WINDOW=0 runs the emulator unseen,
# drawn by what MOBILE_GPU says (host, or swiftshader_indirect on a computer without a graphics card);
# YES=1 installs without asking, and accepts the terms of the Android tools.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"
# shellcheck source=deploy/mobile/android.lock
. deploy/mobile/android.lock

# Neither Expo's tools nor anything else here reports what a contributor does.
export EXPO_NO_TELEMETRY=1
export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
AVD="bragnan-$ANDROID_API"
SERIAL="emulator-5580" # a port of its own: never another project's emulator
WEB_PORT="${BRAGNAN_WEB_PORT:-3000}"
METRO_PORT=8081
EMULATOR_MB=3000 # the phone's own 1.5 GB, and what draws it
IMAGE="system-images/android-$ANDROID_API/google_apis/x86_64"
ANDROID_CLI="$ANDROID_HOME/cmdline-tools/latest/bin/android"
AVDMANAGER="$ANDROID_HOME/cmdline-tools/latest/bin/avdmanager"
ADB="$ANDROID_HOME/platform-tools/adb"
EMULATOR="$ANDROID_HOME/emulator/emulator"
JRE_DIR="$ANDROID_HOME/bragnan-jre-17"

step() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
sha256() { if have sha256sum; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

download() { # url, file, sha256
  curl -fsSL --proto '=https' --tlsv1.2 -o "$2" "$1" || die "could not download $1"
  [ "$(sha256 "$2")" = "$3" ] || die "$1 does not match the checksum of deploy/mobile/android.lock; nothing was installed"
}

# Java 17 or later: the computer's own, else the one setup downloads.
use_java() {
  local major
  if have java; then
    major="$(java -version 2>&1 | sed -n 's/.*version "\([0-9]*\).*/\1/p' | head -n 1)"
    [ "${major:-0}" -lt 17 ] || return 0
  fi
  [ -x "$JRE_DIR/bin/java" ] || return 1
  export JAVA_HOME="$JRE_DIR" PATH="$JRE_DIR/bin:$PATH"
}

avd_folder() { echo "${ANDROID_AVD_HOME:-${ANDROID_USER_HOME:-$HOME/.android}/avd}"; }
avd_exists() { [ -f "$(avd_folder)/$AVD.ini" ]; }
installed() { [ -x "$ADB" ] && [ -x "$EMULATOR" ] && [ -d "$ANDROID_HOME/$IMAGE" ] && avd_exists; }
running() { [ "$("$ADB" -s "$SERIAL" get-state 2>/dev/null)" = device ]; }

setup() {
  [ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] ||
    die "this installs the tools on Linux x86_64 only. Elsewhere, install Android Studio and create an emulator named $AVD; the other commands then work."
  [ -r /dev/kvm ] && [ -w /dev/kvm ] ||
    die "the emulator needs /dev/kvm: turn on virtualization in the firmware, or run: sudo usermod -aG kvm $USER (then sign in again)"
  have unzip || die "unzip is missing"
  if installed; then
    c_ok "the Android tools and the emulator $AVD are installed, in $ANDROID_HOME"
    return 0
  fi
  if [ "${YES:-0}" != 1 ]; then
    [ -t 0 ] || die "the Android tools are not installed: run make mobile-setup in a terminal, or YES=1 make mobile-setup"
    c_info "the emulator and Android $ANDROID_API go into $ANDROID_HOME: a 2 GB download, about 8 GB on disk"
    c_info "Google's terms apply to them: https://developer.android.com/studio/terms"
    local answer
    read -r -p "  Install them and accept these terms? [y/N] " answer
    case "$answer" in y | Y | yes) ;; *) die "nothing was installed" ;; esac
  fi
  local tmp
  tmp="$(mktemp -d "${XDG_CACHE_HOME:-$HOME/.cache}/bragnan-mobile-XXXXXX")"
  # shellcheck disable=SC2064 # the folder of now
  trap "rm -rf '$tmp'" EXIT
  mkdir -p "$ANDROID_HOME"

  if ! use_java; then
    step "Java 17, for the Android tools"
    download "https://github.com/adoptium/temurin17-binaries/releases/download/jdk-${JRE_RELEASE/+/%2B}/OpenJDK17U-jre_x64_linux_hotspot_${JRE_RELEASE/+/_}.tar.gz" \
      "$tmp/jre.tar.gz" "$JRE_SHA256_x64"
    mkdir -p "$JRE_DIR"
    tar -xzf "$tmp/jre.tar.gz" -C "$JRE_DIR" --strip-components=1
    use_java || die "the downloaded Java does not start"
  fi
  c_ok "Java"

  if [ ! -x "$ANDROID_CLI" ]; then
    step "The Android command-line tools"
    download "https://dl.google.com/android/repository/commandlinetools-linux-${ANDROID_TOOLS_VERSION}_latest.zip" \
      "$tmp/tools.zip" "$ANDROID_TOOLS_SHA256_linux"
    unzip -q "$tmp/tools.zip" -d "$tmp"
    mkdir -p "$ANDROID_HOME/cmdline-tools"
    mv "$tmp/cmdline-tools" "$ANDROID_HOME/cmdline-tools/latest"
  fi
  c_ok "Android command-line tools"

  step "adb, the emulator and Android $ANDROID_API"
  # Without the usage figures it otherwise sends to Google.
  # More than a gigabyte: a connection that closes on the way is tried again, twice.
  local try
  for try in 1 2 3; do
    "$ANDROID_CLI" --no-metrics --sdk="$ANDROID_HOME" sdk install platform-tools emulator "$IMAGE" && break
    [ "$try" -lt 3 ] || die "the emulator could not be downloaded: check the connection, then run this again"
    c_info "the download stopped, once more in $((try * 10)) seconds"
    sleep $((try * 10))
  done
  c_ok "adb, emulator, Android $ANDROID_API"

  if ! avd_exists; then
    "$AVDMANAGER" --silent create avd --name "$AVD" --package "${IMAGE//\//;}" --device pixel_7 </dev/null >/dev/null
    # The layout of that phone (411 points wide) on fewer pixels: drawn by the processor, its own
    # screen takes the emulator over the guard's limit.
    local config kept
    config="$(avd_folder)/$AVD.avd/config.ini"
    kept="$(grep -v -E '^(hw\.lcd\.(width|height|density)|hw\.keyboard|showDeviceFrame)=' "$config")"
    printf '%s\n' "$kept" hw.lcd.width=720 hw.lcd.height=1600 hw.lcd.density=280 hw.keyboard=yes showDeviceFrame=no >"$config"
  fi
  c_ok "emulator $AVD"
  c_info "in $ANDROID_HOME: $(du -sh "$ANDROID_HOME" | cut -f1). make mobile-android opens the app in it"
}

# Fails with what to do when the instance does not answer. Prints the address it announces.
announced() { # address of the instance from here
  local body
  body="$(curl -fsS --max-time 10 "$1/.well-known/bragnan" 2>/dev/null)" || return 1
  node -e 'const d = JSON.parse(JSON.parse(process.argv[1]).document); console.log(d.url)' "$body"
}

start_emulator() {
  if running; then
    c_ok "the emulator runs"
    return 0
  fi
  # Said here: what the guard says while it waits goes to the log.
  scripts/guard.sh room "$EMULATOR_MB" || die "the emulator was not started: close something, then try again"
  step "Starting the emulator (one to three minutes the first time)"
  local options=(-avd "$AVD" -port "${SERIAL#emulator-}" -memory 1536 -cores 2 -no-audio -no-boot-anim)
  [ "${MOBILE_WINDOW:-1}" = 1 ] || options+=(-no-window -gpu "${MOBILE_GPU:-host}")
  mkdir -p target/dev-logs
  # In a session of its own: Ctrl-C ends Metro, and the emulator stays for the next time.
  BRAGNAN_GUARD_MEMORY_MB="${BRAGNAN_GUARD_MEMORY_MB:-$EMULATOR_MB}" setsid scripts/guard.sh run --alongside --name emulator -- "$EMULATOR" "${options[@]}" >target/dev-logs/emulator.log 2>&1 </dev/null &
  local emulator=$! deadline=$((SECONDS + 300))
  until [ "$("$ADB" -s "$SERIAL" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]; do
    kill -0 "$emulator" 2>/dev/null && [ "$SECONDS" -lt "$deadline" ] || die "the emulator did not start: see target/dev-logs/emulator.log"
    sleep 2
  done
  c_ok "the emulator runs (make mobile-stop stops it)"
}

metro() { # options of the development server
  # What the demo of the app answers from; without a network, the app is there less the demo.
  pnpm --silent --filter @bragnan/mobile recording
  # Two workers are enough for one app, and leave room for the emulator beside make dev.
  export BRAGNAN_GUARD_MEMORY_MB="${BRAGNAN_GUARD_MEMORY_MB:-1536}"
  exec scripts/guard.sh run --alongside --name metro -- \
    pnpm --filter @bragnan/mobile start --port "$METRO_PORT" --max-workers 2 "$@"
}

android() {
  installed || setup
  start_emulator
  # localhost, in the emulator, is then this computer: the address the instance announces.
  "$ADB" -s "$SERIAL" reverse "tcp:$WEB_PORT" "tcp:$WEB_PORT" >/dev/null
  "$ADB" -s "$SERIAL" reverse "tcp:$METRO_PORT" "tcp:$METRO_PORT" >/dev/null
  if announced "http://localhost:$WEB_PORT" >/dev/null; then
    c_ok "instance: http://localhost:$WEB_PORT, from the emulator too"
  else
    c_warn "no instance answers on http://localhost:$WEB_PORT: start one with make dev, in another terminal"
  fi
  c_info "pair it: My Bragnan, Devices, Pair a device, then copy the link into the app"
  metro --localhost --android
}

lan_address() {
  if [ -n "${BRAGNAN_PHONE_HOST:-}" ]; then
    echo "$BRAGNAN_PHONE_HOST"
  elif have ip; then
    ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p'
  else
    ipconfig getifaddr en0 2>/dev/null || true
  fi
}

phone() {
  local host url said
  host="$(lan_address)"
  [ -n "$host" ] || die "this computer's address on the network was not found: set BRAGNAN_PHONE_HOST"
  url="http://$host:$WEB_PORT"
  if said="$(announced "$url")"; then
    if [ "$said" = "$url" ]; then
      c_ok "instance: $url"
    else
      c_warn "the instance says its address is $said, which a phone cannot open: set BRAGNAN_PUBLIC_URL=$url in .env and start make dev again"
    fi
  else
    c_warn "no instance answers on $url: set BRAGNAN_PUBLIC_URL=$url in .env and start make dev, in another terminal"
  fi
  c_info "phone and computer on the same network; the firewall lets $WEB_PORT and $METRO_PORT in"
  c_info "install Expo Go from the phone's store, then scan the code below (iPhone: with the Camera app)"
  REACT_NATIVE_PACKAGER_HOSTNAME="$host" metro --lan --go
}

# A build for the stores is not what Expo Go runs: its code is reduced, and what is taken out by mistake
# is only missed once the app is open.
try_build() { # apk
  local apk="${1:-}" app=com.bragnan.app at="" pid now
  [ -f "$apk" ] || die "usage: scripts/mobile.sh try path/to/app.apk"
  installed || setup
  start_emulator
  "$ADB" -s "$SERIAL" uninstall "$app" >/dev/null 2>&1 || true
  "$ADB" -s "$SERIAL" install "$apk" >/dev/null || die "the app was not installed"
  "$ADB" -s "$SERIAL" logcat -b crash -c
  "$ADB" -s "$SERIAL" shell am start -W -n "$app/.MainActivity" >/dev/null
  # The button of the demo, the last of the first screen: where it is depends on the phone's language and size.
  for _ in $(seq 30); do
    "$ADB" -s "$SERIAL" shell uiautomator dump /sdcard/screen.xml >/dev/null 2>&1 || true
    at="$("$ADB" -s "$SERIAL" shell cat /sdcard/screen.xml 2>/dev/null | tr '>' '\n' |
      grep "package=\"$app\"" | grep 'class="android.widget.Button"' | tail -n 1 |
      sed -n 's/.*bounds="\[\([0-9]*\),\([0-9]*\)\]\[\([0-9]*\),\([0-9]*\)\]".*/\1 \2 \3 \4/p')" || at=""
    [ -z "$at" ] || break
    sleep 2
  done
  pid="$("$ADB" -s "$SERIAL" shell pidof "$app" | tr -d '\r')" || pid=""
  if [ -n "$at" ] && [ -n "$pid" ]; then
    local x1 y1 x2 y2
    read -r x1 y1 x2 y2 <<<"$at"
    "$ADB" -s "$SERIAL" shell input tap $(((x1 + x2) / 2)) $(((y1 + y2) / 2))
    sleep 15
  fi
  mkdir -p target
  "$ADB" -s "$SERIAL" exec-out screencap -p >target/mobile-try.png
  now="$("$ADB" -s "$SERIAL" shell pidof "$app" | tr -d '\r')" || now=""
  if [ -z "$at" ] || [ -z "$pid" ] || [ "$now" != "$pid" ]; then
    "$ADB" -s "$SERIAL" logcat -b crash -d | head -n 40 >&2
    die "the app did not open, or stopped in its demo: see target/mobile-try.png"
  fi
  c_ok "the app opened, and its demo runs: target/mobile-try.png"
}

stop() {
  if [ -x "$ADB" ] && running; then
    "$ADB" -s "$SERIAL" emu kill >/dev/null
    c_ok "emulator stopped"
  else
    c_info "the emulator does not run"
  fi
}

status() {
  if use_java; then c_ok "Java 17 or later"; else c_info "Java 17 missing (make mobile-setup installs it)"; fi
  if [ -x "$ADB" ]; then c_ok "adb"; else c_info "adb missing (make mobile-setup)"; fi
  if installed; then c_ok "emulator $AVD"; else c_info "emulator missing (make mobile-setup)"; fi
  if [ -x "$ADB" ] && running; then c_ok "the emulator runs"; fi
}

case "${1:-}" in
  try) try_build "${2:-}" ;;
  setup | phone | android | stop | status) "$1" ;;
  *) die "usage: scripts/mobile.sh setup|phone|android|try APK|stop|status" ;;
esac
