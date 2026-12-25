#!/usr/bin/env bash
# The disposable dev VM (ADR-0037), with Lima: a pinned release downloaded into .tools/, a VM of
# its own (LIMA_HOME under .tools/), sized from this computer. Nothing of this computer is shared
# with the VM: the checkout is copied in, one way, by rsync.
#
#   scripts/vm.sh try       a production-like install in the VM (make try); resumes by default
#   scripts/vm.sh dev       the development loop in the VM, real models allowed (make dev-vm)
#   scripts/vm.sh logs      follow the logs of that loop (make dev-vm-logs)
#   scripts/vm.sh shell     a shell in the VM (make vm-shell)
#   scripts/vm.sh stop      stop the VM; everything is kept (make vm-stop)
#   scripts/vm.sh destroy   delete the VM and its data, after a confirmation (make vm-destroy)
#   scripts/vm.sh status    what exists, and the size it would have
#   scripts/vm.sh lima      only download Lima
#   scripts/vm.sh validate  check deploy/vm/bragnan.yaml with that Lima (CI)
#
# VM_CPUS, VM_MEMORY (GiB) and VM_DISK (GiB) override the sizes chosen at creation;
# BRAGNAN_VM_DEV_PORT (3100) and BRAGNAN_VM_TRY_PORT (3180) the ports on this computer;
# VM_SANDBOX=0 leaves the code sandbox (gVisor) out of `try` and `dev`, where it is on by default;
# VM_WORKSHOP=1 builds the workshop's image there too (ADR-0090); `try` turns the workshop on;
# VM_BROWSER=1 the browser's (ADR-0028), the same way; VM_SEARCH=1 adds web search to `try` (SearXNG).
# With both, scripts/live-check.mjs tries a real model on that instance.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"
# shellcheck source=../deploy/vm/lima.lock
. deploy/vm/lima.lock

NAME=bragnan
TOOLS="$BRAGNAN_ROOT/.tools"
LIMA_DIR="$TOOLS/lima/$LIMA_VERSION"
LIMACTL="$LIMA_DIR/bin/limactl"
DEV_PORT="${BRAGNAN_VM_DEV_PORT:-3100}"
TRY_PORT="${BRAGNAN_VM_TRY_PORT:-3180}"
# Lima keeps sockets in LIMA_HOME, and a socket path has to stay short (104 bytes on macOS).
LIMA_HOME="$TOOLS/lima-home"
[ "${#LIMA_HOME}" -le 60 ] || LIMA_HOME="${XDG_CACHE_HOME:-$HOME/.cache}/bragnan-lima"
export LIMA_HOME

step() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
ask_yes() { # question; yes by default; no without a terminal
  local a
  [ -t 0 ] || return 1
  printf '%s [Y/n]: ' "$1"
  IFS= read -r a || a=""
  case "$a" in "" | y | Y | yes) return 0 ;; *) return 1 ;; esac
}

# ── Lima ─────────────────────────────────────────────────────────────────────────────────────

platform() { # Lima's name for this OS and processor
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$os" in
    Linux) [ "$arch" = arm64 ] && arch=aarch64 ;;
    Darwin) [ "$arch" = aarch64 ] && arch=arm64 ;;
    *)
      die "the dev VM runs on Linux and macOS. On Windows, run this in WSL 2 (Windows 11 offers the virtualization it needs)."
      ;;
  esac
  case "$os-$arch" in
    Linux-x86_64 | Linux-aarch64 | Darwin-arm64 | Darwin-x86_64) echo "$os-$arch" ;;
    *) die "no Lima release for $os on $arch" ;;
  esac
}

sha256() { if have sha256sum; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

ensure_lima() {
  if [ -x "$LIMACTL" ]; then return 0; fi
  local plat sum_var want tmp archive
  plat="$(platform)"
  sum_var="LIMA_SHA256_${plat//-/_}"
  want="${!sum_var:-}"
  [ -n "$want" ] || die "deploy/vm/lima.lock has no checksum for $plat"
  step "Downloading Lima $LIMA_VERSION into .tools/ (once)"
  tmp="$(mktemp -d)"
  archive="lima-$LIMA_VERSION-$plat.tar.gz"
  curl -fsSL --proto '=https' --tlsv1.2 -o "$tmp/$archive" \
    "https://github.com/lima-vm/lima/releases/download/v$LIMA_VERSION/$archive" ||
    { rm -rf "$tmp"; die "could not download $archive"; }
  if [ "$(sha256 "$tmp/$archive")" != "$want" ]; then
    rm -rf "$tmp"
    die "$archive does not match the checksum of deploy/vm/lima.lock; nothing was installed"
  fi
  mkdir -p "$LIMA_DIR"
  tar -xzf "$tmp/$archive" -C "$LIMA_DIR"
  rm -rf "$tmp"
  c_ok "Lima $LIMA_VERSION in ${LIMA_DIR#"$BRAGNAN_ROOT"/}"
}

qemu_packages() { # the package manager's command that installs QEMU, or nothing
  local arch
  arch="$(uname -m)"
  if have apt-get; then
    if [ "$arch" = x86_64 ]; then echo "apt-get install -y qemu-system-x86 qemu-utils"; else echo "apt-get install -y qemu-system-arm qemu-efi-aarch64 qemu-utils"; fi
  elif have dnf; then echo "dnf install -y qemu-kvm qemu-img"
  elif have pacman; then echo "pacman -S --needed --noconfirm qemu-base"
  elif have zypper; then
    if [ "$arch" = x86_64 ]; then echo "zypper --non-interactive install qemu-x86 qemu-tools"; else echo "zypper --non-interactive install qemu-arm qemu-tools"; fi
  fi
}

ensure_hypervisor() {
  [ "$(uname -s)" = Linux ] || return 0 # macOS: Apple's Virtualization framework, built in
  local q cmd
  q="qemu-system-$(uname -m)"
  if ! have "$q" || ! have qemu-img; then
    cmd="$(qemu_packages)"
    [ -n "$cmd" ] || die "the dev VM needs QEMU ($q and qemu-img): install it with your package manager"
    echo "The dev VM needs QEMU, from your distribution: sudo $cmd"
    if ask_yes "Install it now (asks for your password once)?"; then
      # shellcheck disable=SC2086 # the command is ours, split on purpose
      sudo $cmd
    else
      die "install QEMU (sudo $cmd), then run this again"
    fi
    have "$q" || die "$q is still missing"
  fi
  if [ ! -r /dev/kvm ] || [ ! -w /dev/kvm ]; then
    die "this user cannot use /dev/kvm: sudo usermod -aG kvm $USER, log in again, then run this again (without KVM the VM would be far too slow)"
  fi
}

# ── Size ─────────────────────────────────────────────────────────────────────────────────────

clamp() { # value min max
  local v="$1"
  [ "$v" -lt "$2" ] && v="$2"
  [ "$v" -gt "$3" ] && v="$3"
  echo "$v"
}

host_memory_mib() {
  case "$(uname -s)" in
    Linux) awk '/^MemTotal:/ { print int($2 / 1024) }' /proc/meminfo ;;
    Darwin) echo $(($(sysctl -n hw.memsize) / 1048576)) ;;
  esac
}

host_cpus() {
  case "$(uname -s)" in
    Linux) nproc ;;
    Darwin) sysctl -n hw.ncpu ;;
  esac
}

free_disk_gib() { # under LIMA_HOME (or the nearest existing parent)
  local d="$LIMA_HOME"
  while [ ! -d "$d" ]; do d="$(dirname "$d")"; done
  df -Pk "$d" | awk 'NR == 2 { print int($4 / 1048576) }'
}

# Half of this computer's memory and processors, within bounds; a sparse 40 GiB disk.
size_vm() {
  local mem_mib cpus
  mem_mib="$(host_memory_mib)"
  cpus="$(host_cpus)"
  VM_MEM="${VM_MEMORY:-$(clamp $((mem_mib / 2048)) 4 8)}"
  VM_CPU="${VM_CPUS:-$(clamp $((cpus / 2)) 2 8)}"
  VM_DSK="${VM_DISK:-40}"
  HOST_MEM_MIB="$mem_mib"
  HOST_CPUS="$cpus"
}

check_room() {
  size_vm
  if [ "$HOST_MEM_MIB" -lt 7680 ] && [ -z "${VM_MEMORY:-}" ]; then
    die "this computer has $((HOST_MEM_MIB / 1024)) GiB of memory: the dev VM needs about 8 GiB in all. Use make dev (the offline model), or the all-in-one image (docs/operations/all-in-one.md)."
  fi
  local free
  free="$(free_disk_gib)"
  if [ "$free" -lt 25 ]; then
    die "$free GiB free under $LIMA_HOME: the dev VM needs 25 GiB (its disk grows up to $VM_DSK GiB)"
  fi
  "$BRAGNAN_ROOT/scripts/guard.sh" room $((VM_MEM * 1024)) || die "the dev VM was not created"
}

# ── The VM ───────────────────────────────────────────────────────────────────────────────────

lima() { "$LIMACTL" "$@"; }

vm_status() { lima list --format '{{.Status}}' "$NAME" 2>/dev/null || true; }

guest() { # a command in the VM, from the copy of the checkout, in a login shell (with this
  # terminal when there is one: questions and Ctrl-C reach the VM)
  lima shell --workdir "$GUEST_HOME/bragnan" "$NAME" -- bash -lc "$*"
}

vm_up() {
  ensure_lima
  ensure_hypervisor
  case "$(vm_status)" in
    Running) ;;
    Stopped)
      size_vm
      "$BRAGNAN_ROOT/scripts/guard.sh" room $((VM_MEM * 1024)) || die "the dev VM was not started"
      step "Starting the dev VM"
      lima start --tty=false --timeout 30m "$NAME"
      ;;
    "")
      check_room
      step "Creating the dev VM: $VM_CPU processors, $VM_MEM GiB of memory, a $VM_DSK GiB disk (this computer: $HOST_CPUS, $((HOST_MEM_MIB / 1024)) GiB)"
      c_info "the first start installs Docker, gVisor, Rust and Node.js in it: count 5 to 10 minutes"
      lima create --tty=false --name "$NAME" --cpus "$VM_CPU" --memory "$VM_MEM" --disk "$VM_DSK" \
        --set ".portForwards[0].hostPort = $DEV_PORT | .portForwards[1].hostPort = $TRY_PORT" \
        deploy/vm/bragnan.yaml
      lima start --tty=false --timeout 30m "$NAME"
      ;;
    *) die "the dev VM is $(vm_status): see make vm-shell, or make vm-destroy to start over" ;;
  esac
  GUEST_HOME="$(lima shell "$NAME" -- printenv HOME)"
  # A connection opened before provisioning added the user to the docker group lacks the group.
  if ! lima shell "$NAME" -- docker info >/dev/null 2>&1; then
    ssh -F "$LIMA_HOME/$NAME/ssh.config" -O exit "lima-$NAME" >/dev/null 2>&1 || true
  fi
  lima shell "$NAME" -- test -f /etc/bragnan/dev-vm || die "the dev VM is not provisioned: make vm-destroy, then try again"
}

# What git ignores stays out (target/, node_modules/, .env, data/, …), and so does .git; the
# VM's own copies of those are kept. Tracked files deleted here are deleted there.
sync_code() {
  local ignored
  ignored="$(mktemp)"
  git ls-files -z --others --ignored --exclude-standard --directory |
    tr '\0' '\n' | sed -e 's|^|/|' -e 's|\([][*?]\)|\\\1|g' >"$ignored"
  rsync -a --delete -e "ssh -F $LIMA_HOME/$NAME/ssh.config" \
    --include=/.env.example --exclude=/.env --exclude='/.env.*' --exclude=/.git --exclude=/.agent \
    --exclude=/.tools --exclude=/data --exclude=/target --exclude=node_modules/ --exclude=.next/ \
    --exclude-from="$ignored" ./ "lima-$NAME:bragnan/"
  rm -f "$ignored"
}

cmd_try() {
  vm_up
  step "Copying the checkout into the VM"
  sync_code
  c_ok "copied (one way; nothing comes back)"
  step "Building the images in the VM"
  c_info "the first build takes 10 to 20 minutes; later ones reuse what did not change"
  guest "docker build -f deploy/docker/server.Dockerfile -t bragnan-server:dev . && docker build -f deploy/docker/web.Dockerfile -t bragnan-web:dev . && docker build -f deploy/docker/manager.Dockerfile -t bragnan-manager:dev ."
  c_ok "bragnan-server:dev, bragnan-web:dev and bragnan-manager:dev"
  local sandbox=--no-sandbox features="" setting
  if [ "${VM_SANDBOX:-1}" = 1 ]; then
    # The installer turns the sandbox on with gVisor, and takes this image for version dev.
    guest "docker build -q -f deploy/docker/sandbox-runtime.Dockerfile -t bragnan-sandbox-runtime:dev . >/dev/null"
    if [ "${VM_WORKSHOP:-0}" = 1 ]; then
      guest "docker build -q -f deploy/docker/sandbox-workshop.Dockerfile -t bragnan-sandbox-workshop:dev . >/dev/null"
      features="BRAGNAN_SANDBOX_WORKSHOP=true"
    fi
    if [ "${VM_BROWSER:-0}" = 1 ]; then
      guest "docker build -q -f deploy/docker/sandbox-browser.Dockerfile -t bragnan-sandbox-browser:dev . >/dev/null"
      features="$features BRAGNAN_SANDBOX_INTERNET=true BRAGNAN_SANDBOX_BROWSER=true BRAGNAN_SANDBOX_BROWSER_ENGINE=full"
    fi
    sandbox=--sandbox
  fi
  step "Installing, as on a server"
  # On from the start: the image of a feature that is off is removed, and these are in no registry.
  guest "$features deploy/install/install.sh install --dir ~/bragnan-try --project bragnan-try --http-port 3080 --url http://localhost:$TRY_PORT --server-image bragnan-server --web-image bragnan-web --version dev $sandbox"
  for setting in $features; do
    guest "grep -qx '$setting' ~/bragnan-try/.env || { sed -i '/^${setting%%=*}=/d' ~/bragnan-try/.env && echo '$setting' >>~/bragnan-try/.env; }"
  done
  [ "$sandbox" = --no-sandbox ] || c_ok "sandbox on (gVisor)"
  if [ "${VM_SEARCH:-0}" = 1 ]; then
    guest "deploy/install/install.sh component add search --dir ~/bragnan-try"
  fi
  echo
  c_ok "running in the dev VM: http://localhost:$TRY_PORT"
  c_info "make try again applies your changes and keeps the data; make vm-destroy starts over"
}

cmd_dev() {
  vm_up
  step "Copying the checkout into the VM"
  sync_code
  if ! guest "test -f .env"; then
    step "Preparing the checkout in the VM (its own .env and secrets)"
    guest "scripts/setup.sh"
    guest "sed -i -e 's|^BRAGNAN_PUBLIC_URL=.*|BRAGNAN_PUBLIC_URL=http://localhost:$DEV_PORT|' .env"
  else
    # node_modules/ is not copied: the VM keeps its own, and a workspace package or dependency
    # added since it was prepared is missing from it until pnpm installs again.
    step "Installing the JS dependencies in the VM"
    guest "pnpm install --frozen-lockfile"
  fi
  step "Development in the VM: http://localhost:$DEV_PORT (real models allowed); Ctrl-C stops"
  c_info "your edits here are copied into the VM every 2 seconds"
  (
    while sleep 2; do sync_code >/dev/null 2>&1 || true; done
  ) &
  # Global, not local: the EXIT trap runs after this function has returned.
  SYNCER=$!
  trap 'kill "$SYNCER" 2>/dev/null || true' EXIT
  trap 'exit 130' INT TERM
  case "${LOGS:-0}" in 0 | 1) ;; *) die "LOGS is 0 or 1" ;; esac
  guest "LOGS=${LOGS:-0} DEV_SANDBOX=${VM_SANDBOX:-1} DEV_WORKSHOP=${VM_WORKSHOP:-0} make dev"
}

cmd_logs() {
  [ -x "$LIMACTL" ] && [ "$(vm_status)" = Running ] || die "the dev VM is not running: make dev-vm starts it"
  GUEST_HOME="$(lima shell "$NAME" -- printenv HOME)"
  guest "tail -n 100 -F target/dev-logs/api.log target/dev-logs/worker.log target/dev-logs/web.log"
}

cmd_shell() {
  vm_up
  lima shell --workdir "$GUEST_HOME/bragnan" "$NAME" 2>/dev/null || lima shell "$NAME"
}

cmd_stop() {
  [ -x "$LIMACTL" ] || { c_info "no dev VM"; return 0; }
  case "$(vm_status)" in
    Running)
      lima stop "$NAME"
      c_ok "dev VM stopped; everything in it is kept (make try or make dev-vm starts it again)"
      ;;
    "") c_info "no dev VM" ;;
    *) c_info "the dev VM is $(vm_status)" ;;
  esac
}

cmd_destroy() {
  [ -x "$LIMACTL" ] && [ -n "$(vm_status)" ] || { c_info "no dev VM"; return 0; }
  echo "This deletes the dev VM and everything in it (its copy of the checkout, the try install and its data)."
  echo "Nothing on this computer is touched."
  if [ "${YES:-0}" != 1 ]; then
    local a
    [ -t 0 ] || die "give YES=1 to confirm without a terminal"
    printf 'Delete the dev VM? [y/N]: '
    IFS= read -r a || a=""
    case "$a" in y | Y | yes) ;; *) die "nothing was deleted" ;; esac
  fi
  lima delete --force "$NAME"
  c_ok "dev VM deleted; the next make try starts from scratch"
}

cmd_status() {
  size_vm
  echo "Lima:     $LIMA_VERSION $([ -x "$LIMACTL" ] && echo "(in ${LIMA_DIR#"$BRAGNAN_ROOT"/})" || echo "(not downloaded yet)")"
  echo "LIMA_HOME: $LIMA_HOME"
  echo "VM:       $([ -x "$LIMACTL" ] && vm_status || true)"
  echo "Size:     $VM_CPU processors, $VM_MEM GiB of memory, $VM_DSK GiB disk (this computer: $HOST_CPUS, $((HOST_MEM_MIB / 1024)) GiB, $(free_disk_gib) GiB free)"
  echo "Ports:    make dev-vm on http://localhost:$DEV_PORT, make try on http://localhost:$TRY_PORT"
}

# Run from a shell in the VM (make vm-shell), this would try to start a VM inside the VM.
if [ -f /etc/bragnan/dev-vm ]; then
  die "this is already the dev VM (make vm-shell): type exit to return to your computer, and run this command there"
fi

case "${1:-}" in
  try) cmd_try ;;
  dev) cmd_dev ;;
  logs) cmd_logs ;;
  shell) cmd_shell ;;
  stop) cmd_stop ;;
  destroy) cmd_destroy ;;
  status) cmd_status ;;
  lima) ensure_lima ;;
  validate)
    ensure_lima
    LIMA_HOME="$(mktemp -d)" "$LIMACTL" validate deploy/vm/bragnan.yaml
    ;;
  *) die "usage: scripts/vm.sh try|dev|logs|shell|stop|destroy|status|lima|validate" ;;
esac
