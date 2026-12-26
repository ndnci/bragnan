#!/usr/bin/env bash
# Tests what the installer (deploy/install/install.sh) says and does when a server is not as expected:
# gVisor that cannot be had the usual way, a domain that does not point here yet, a copy piped from
# curl. Also that the Caddyfile passes the visitor's address on. Everything runs in throwaway containers without network, where docker, apt-get, curl and the DNS
# are stand-ins: nothing on this machine is touched. The whole install is scripts/test-install.sh.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"

IMAGE="debian:13-slim"
CADDY_IMAGE="$(sed -n 's/^ *image: \(caddy:.*\)$/\1/p' deploy/compose/compose.yml)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
chmod 755 "$tmp"
log="$tmp/out.log"
check() { # description, then the test
  local what="$1"
  shift
  if "$@"; then c_ok "$what"; else
    sed 's/^/    /' "$log" >&2
    die "FAILED: $what"
  fi
}
says() { grep -qF -- "$1" "$log"; }
quiet_about() { ! grep -qF -- "$1" "$log"; }

# A copy as a release publishes it.
scripts/fill-template.sh --version 9.9.9 --repository-url https://github.com/example-owner/bragnan \
  deploy/install/install.sh >"$tmp/install.sh"
chmod 755 "$tmp/install.sh"

# --- The stand-ins. FAKE_* choose what goes wrong. ---
mkdir -p "$tmp/bin" "$tmp/www"
stand_in() { cat >"$tmp/bin/$1"; chmod 755 "$tmp/bin/$1"; }
stand_in docker <<'EOF'
#!/bin/bash
case "$*" in
  *Runtimes*) if [ -e /run/runsc-registered ]; then echo '{"runc":{},"runsc":{}}'; else echo '{"runc":{}}'; fi ;;
  *SecurityOptions*) [ -z "${FAKE_ROOTLESS:-}" ] || echo '["name=seccomp","name=rootless"]' ;;
  "context inspect "*) echo "unix://${FAKE_ROOTLESS:-/var/run/docker.sock}" ;;
  "compose version --short") echo 2.40.0 ;;
  "version "*) echo 29.0.0 ;;
  "run "*"--runtime runsc"*)
    echo "docker run runsc: $(cat /run/runsc-registered)" >>/tmp/calls
    if [ -n "${FAKE_STARTS_NOTHING:-}" ] || grep -q distribution "$(cat /run/runsc-registered)"; then
      # What Docker answered on the server of the incident (ADR-0127).
      echo 'docker: Error response from daemon: OCI runtime start failed: starting container: setting up network: creating interfaces from net namespace "/proc/4242/ns/net": cannot run with network enabled in root network namespace' >&2
      printf '\nRun %s for more information\n' "'docker run --help'" >&2
      exit 125
    fi ;;
esac
EOF
# Registers itself, as the real one does. The distribution's is the same program with another name inside.
stand_in runsc-program <<'EOF'
#!/bin/bash
[ "$1" = install ] && echo "$0" >/run/runsc-registered
EOF
{ cat "$tmp/bin/runsc-program"; echo "# distribution"; } >"$tmp/bin/runsc-distribution"
chmod 755 "$tmp/bin/runsc-distribution"
stand_in dpkg-query <<'EOF'
#!/bin/bash
[ -s /run/runsc-package ] && echo "install ok installed|$(cat /run/runsc-package)"
EOF
stand_in apt-cache <<'EOF'
#!/bin/bash
[ -e /etc/apt/sources.list.d/gvisor.list ] && [ -e /run/apt-read-it ] && echo "     runsc | 20261222.0 | https://storage.googleapis.com/gvisor/releases release/main amd64 Packages"
echo "     runsc | 0.0~20240729.0-7 | http://archive.ubuntu.com/ubuntu resolute/universe amd64 Packages"
EOF
stand_in apt-get <<'EOF'
#!/bin/bash
echo "apt-get $*" >>/tmp/calls
list=/etc/apt/sources.list.d/gvisor.list
case " $* " in
  *" update "*)
    [ -e "$list" ] || exit 0
    if [ -n "${FAKE_APT_403:-}" ]; then
      echo "E: Failed to fetch https://storage.googleapis.com/gvisor/releases/dists/release/InRelease  403  Forbidden [IP: 2607:f8b0:4020:c0b::cf 443]" >&2
      exit 100
    fi
    # apt drops root to read these: only what everybody may read counts.
    for f in "$list" /usr/share/keyrings/gvisor-archive-keyring.gpg; do
      [ "$(stat -c %a "$f")" = 644 ] || { echo "E: The repository is not signed." >&2; exit 100; }
    done
    if [ -n "${FAKE_APT_SILENT:-}" ]; then
      # A host that does not answer is only a warning for apt, unless it is told otherwise.
      echo "W: Some index files failed to download. They have been ignored, or old ones used instead." >&2
      [[ "$*" != *Error-Mode=any* ]] || { echo "E: Some index files failed to download." >&2; exit 100; }
      exit 0
    fi
    touch /run/apt-read-it ;;
  *" remove "*" runsc "*) rm -f /usr/bin/runsc /run/runsc-package ;;
  *" runsc=20261222.0 "*) cp /fake/bin/runsc-program /usr/bin/runsc; echo 20261222.0 >/run/runsc-package ;;
  *" runsc "*) cp /fake/bin/runsc-distribution /usr/bin/runsc; echo 0.0~20240729.0-7 >/run/runsc-package ;;
  *" bzip2 "*) printf '#!/bin/sh\nexec cat\n' >/usr/bin/bzip2; chmod 755 /usr/bin/bzip2 ;;
esac
EOF
stand_in gpg <<'EOF'
#!/bin/bash
while [ $# -gt 0 ]; do [ "$1" = -o ] && out="$2"; shift; done
echo key >"$out"
EOF
stand_in curl <<'EOF'
#!/bin/bash
v4=0 out=/dev/stdout
while [ $# -gt 0 ]; do
  case "$1" in -4) v4=1 ;; -o) out="$2"; shift ;; https://*) url="$1" ;; -H | --proto | --max-time) shift ;; esac
  shift
done
echo "curl v4=$v4 $url" >>/tmp/calls
case "$url" in
  https://checkip.amazonaws.com) echo "${FAKE_OUTSIDE:-}" ;;
  https://cloudflare-dns.com/*type=A) [ -z "${FAKE_DOH:-}" ] || echo "{\"Answer\":[{\"data\":\"$FAKE_DOH\"}]}" ;;
  https://gvisor.dev/archive.key) echo key >"$out" ;;
  https://storage.googleapis.com/*)
    [ -z "${FAKE_NO_ARCHIVE:-}" ] || exit 22
    [ "$v4" = 1 ] || [ -z "${FAKE_APT_403:-}" ] || exit 22
    cp "/fake/www/${url##*/}" "$out" ;;
  https://github.com/*) cp "/fake/www/${url##*/}" "$out" ;;
  *) exit 6 ;;
esac
EOF
stand_in getent <<'EOF'
#!/bin/bash
for a in ${FAKE_DNS:-}; do echo "$a STREAM $2"; done
EOF
stand_in ip <<'EOF'
#!/bin/bash
for a in ${FAKE_LOCAL:-10.0.0.5}; do echo "2: eth0 inet $a/24 scope global eth0"; done
EOF
# The archive: bzip2 is a stand-in that copies, so a plain tar is enough.
cp "$tmp/bin/runsc-program" "$tmp/www/runsc"
tar -C "$tmp/www" -cf "$tmp/www/gvisor.tar.bz2" runsc
(cd "$tmp/www" && sha512sum gvisor.tar.bz2 >gvisor.tar.bz2.sha512)

in_container() { # NAME=value… -- a script for bash
  local -a env=()
  while [ "$1" != -- ]; do env+=(-e "$1"); shift; done
  docker run --rm --network none --memory 256m --cpus 1 -v "$tmp:/fake:ro" -e PATH=/fake/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    "${env[@]}" "$IMAGE" bash -c "$2" >"$log" 2>&1
}
# shellcheck disable=SC2016 # expanded in the container
# After `host --sandbox`: whether it worked, what is left for apt, and the calls made.
after='code=$?; echo "exit=$code"; ls /etc/apt/sources.list.d/gvisor.list /usr/share/keyrings/gvisor-archive-keyring.gpg 2>/dev/null | sed "s/^/left: /"; command -v runsc | sed "s/^/runsc: /"; cat /tmp/calls'
host="/fake/install.sh host --sandbox --install-deps </dev/null; $after"

echo "gVisor"
in_container -- "$host"
check "its package is installed, from files apt can read" says "runsc: /usr/bin/runsc"
check "and registered with Docker" says "exit=0"
check "its source stays, for updates" says "left: /etc/apt/sources.list.d/gvisor.list"

in_container FAKE_APT_403=1 -- "$host"
check "when Google refuses the IPv6 address, the archive comes over IPv4" says "runsc: /usr/local/bin/runsc"
check "and it works" says "exit=0"
check "the reason is said" says "refuses this server's IPv6 address (403 Forbidden)"
check "no broken source is left for apt" quiet_about "left:"

in_container FAKE_APT_403=1 FAKE_NO_ARCHIVE=1 -- "$host"
check "when nothing can be downloaded, it stops" says "exit=1"
check "says why" says "could not be downloaded either, over IPv6 or IPv4"
check "and what to do" says "https://gvisor.dev/docs/user_guide/install/"
check "leaving nothing behind" quiet_about "left:"

ours='mkdir -p /etc/apt/sources.list.d; echo "deb [arch=amd64 signed-by=/usr/share/keyrings/gvisor-archive-keyring.gpg] https://storage.googleapis.com/gvisor/releases release main" >/etc/apt/sources.list.d/gvisor.list;'
in_container FAKE_APT_403=1 -- "$ours $host"
check "a broken source of an earlier try is removed" quiet_about "left:"
theirs='mkdir -p /etc/apt/sources.list.d; echo "deb https://mirror.example.org/gvisor release main" >/etc/apt/sources.list.d/gvisor.list;'
in_container FAKE_APT_403=1 -- "$theirs $host; cat /etc/apt/sources.list.d/gvisor.list"
check "a source somebody else wrote stays as it is" says "deb https://mirror.example.org/gvisor release main"

mv "$tmp/www/gvisor.tar.bz2" "$tmp/www/good"; echo tampered >"$tmp/www/gvisor.tar.bz2"
in_container FAKE_APT_403=1 -- "$host"
check "an archive that does not match its checksum is refused" says "does not match its checksum"
check "and not installed" quiet_about "runsc:"
mv "$tmp/www/good" "$tmp/www/gvisor.tar.bz2"

in_container FAKE_APT_SILENT=1 -- "$host"
check "when the source does not answer, the distribution's package is never taken instead" says "runsc: /usr/local/bin/runsc"
check "and the archive works" says "exit=0"
in_container FAKE_STARTS_NOTHING=1 -- "$host"
check "a gVisor that Docker lists but that starts nothing is refused" says "exit=1"
check "with the engine's own words" says "cannot run with network enabled in root network namespace"
check "after a single try" test "$(grep -c '^docker run runsc' "$log")" = 1
old='cp /fake/bin/runsc-distribution /usr/bin/runsc; echo 0.0~20240729.0-7 >/run/runsc-package; echo /usr/bin/runsc >/run/runsc-registered;'
in_container -- "$old $host"
check "the distribution's own, already registered, is replaced" says "runsc=20261222.0"
check "and the new one starts a container" says "exit=0"
check "without ever starting one with the old" test "$(grep -c '^docker run runsc' "$log")" = 1
in_container FAKE_APT_SILENT=1 -- "$old $host"
check "replaced by the archive, it is removed" says "remove -y -qq runsc"
check "and Docker uses the new one" says "docker run runsc: /usr/local/bin/runsc"
in_container -- "echo 20261222.0 >/run/runsc-package; cp /fake/bin/runsc-program /usr/bin/runsc; echo /usr/bin/runsc >/run/runsc-registered; $host"
check "one that works is proved and left alone" quiet_about "apt-get"
check "and said to work" says "a container really started with it"

echo "Docker without root"
tar -C deploy/compose -czf "$tmp/www/bragnan-deploy-9.9.9.tar.gz" compose.yml Caddyfile initdb
(cd "$tmp/www" && sha256sum bragnan-deploy-9.9.9.tar.gz >SHA256SUMS)
dry="/fake/install.sh install --dry-run --yes --sandbox </dev/null; echo exit=\$?"
in_container FAKE_ROOTLESS=/run/user/1007/docker.sock -- "$dry"
check "the services that reach the engine get the person's own socket" \
  says "BRAGNAN_DOCKER_SOCKET=/run/user/1007/docker.sock"
check "in the group its owner has inside a container" says "BRAGNAN_DOCKER_GID=0"
in_container FAKE_ROOTLESS=/run/user/1007/docker.sock -- \
  "mkdir -p /run/user/1007; cd /run/user/1007; : >docker.sock; chown :989 docker.sock; echo \$\$ >docker.pid; $dry"
check "or in the group docker, when the machine has one" says "BRAGNAN_DOCKER_GID=989"
in_container FAKE_ROOTLESS=/run/user/1007/docker.sock DOCKER_HOST=unix:///run/user/1008/docker.sock -- "$dry"
check "DOCKER_HOST wins over the context, as it does for docker" \
  says "BRAGNAN_DOCKER_SOCKET=/run/user/1008/docker.sock"
in_container FAKE_ROOTLESS=/var/run/docker.sock -- "$dry"
check "run by the manager, where the socket has its usual name, the path stays as it is" \
  quiet_about "BRAGNAN_DOCKER_SOCKET"
in_container -- "$dry"
check "with the Docker of the machine, nothing changes" quiet_about "BRAGNAN_DOCKER_SOCKET"
rm "$tmp/www/bragnan-deploy-9.9.9.tar.gz" "$tmp/www/SHA256SUMS"

echo "The domain"
look="/fake/install.sh check --domain ai.example.org </dev/null; cat /tmp/calls 2>/dev/null; true"
in_container FAKE_LOCAL=203.0.114.7 -- "$look"
check "a name that does not resolve: the record to create, with this server's address" \
  grep -qE '^ +A +ai\.example\.org +203\.0\.114\.7$' "$log"
check "no AAAA record without IPv6" quiet_about "AAAA"
check "a public address on the machine is not asked outside" quiet_about "checkip.amazonaws.com"
in_container "FAKE_LOCAL=203.0.114.7 2a01:4f8::7" -- "$look"
check "an AAAA record with IPv6" grep -qE '^ +AAAA +ai\.example\.org +2a01:4f8::7$' "$log"
in_container FAKE_OUTSIDE=203.0.114.9 -- "$look"
check "behind NAT, the address the internet sees" grep -qE '^ +A +ai\.example\.org +203\.0\.114\.9$' "$log"
in_container FAKE_OUTSIDE=203.0.114.9 FAKE_DNS=203.0.114.9 -- "$look"
check "behind NAT, a right record is recognised" says "ai.example.org points to this machine"
in_container -- "$look"
check "without any known address, words instead of a wrong value" says "the public IPv4 address of this server"
in_container FAKE_LOCAL=203.0.114.7 "FAKE_DNS=203.0.114.7 2a01:4f8::1" -- "$look"
check "an old address beside the right one" says "also points to 2a01:4f8::1"
in_container FAKE_LOCAL=203.0.114.7 FAKE_DNS=104.21.3.4 -- "$look"
check "Cloudflare's proxy is recognised" says "goes through Cloudflare's proxy"
check "a name alone is never sent to a public resolver" quiet_about "dns-query"

# On a terminal: the first answer looks again (public resolvers know the new record), the second goes on.
on_terminal='printf "1\n" | script -qec "/fake/install.sh install --domain ai.example.org" /dev/null; cat /tmp/calls; true'
in_container FAKE_LOCAL=203.0.114.7 FAKE_DOH=203.0.114.7 -- "$on_terminal"
check "a terminal is asked whether to look again" says "1. Look again"
check "a record created meanwhile is seen, through a public resolver" says "ai.example.org points to this machine"
check "then the install goes on" says "bragnan-deploy-9.9.9.tar.gz"
in_container FAKE_LOCAL=203.0.114.7 -- "${on_terminal/1\\n/2\\n}"
check "going on without the record is always possible" says "bragnan-deploy-9.9.9.tar.gz"

echo "The visitor's address"
ranges() { grep -oE '[0-9.]+/[0-9]+' | sort; }
check "Bragnan and the installer know the same Cloudflare networks" test \
  "$(sed -n '/^CLOUDFLARE_V4="/,/"$/p' deploy/install/install.sh | ranges)" = \
  "$(sed -n '/pub const CLOUDFLARE/,/^];/p' crates/core/src/proxies.rs | ranges)"
# The published Caddyfile, over plain HTTP, in front of a stand-in for the web app that answers with the
# X-Forwarded-For it got: what a visitor wrote stays on the left, the address Caddy saw comes last
# (crates/core/src/proxies.rs reads it from there).
mkdir -p "$tmp/caddy"
{
  cat deploy/compose/Caddyfile
  printf ':3000 {\n\trespond "seen={header.X-Forwarded-For}"\n}\n'
} >"$tmp/caddy/Caddyfile"
chmod -R a+rX "$tmp/caddy"
docker run --rm --network none --add-host web:127.0.0.1 -e BRAGNAN_DOMAIN=http://ai.example.org \
  -v "$tmp/caddy:/etc/caddy:ro" "$CADDY_IMAGE" sh -c '
    caddy validate --config /etc/caddy/Caddyfile >/tmp/validate 2>&1 || { cat /tmp/validate; exit 1; }
    caddy start --config /etc/caddy/Caddyfile >/dev/null 2>&1
    wget -qO- --header "Host: ai.example.org" --header "X-Forwarded-For: 198.51.100.66" http://127.0.0.1/
    echo; wget -qO- --header "Host: ai.example.org" http://127.0.0.1/' >"$log" 2>&1 || true
check "Caddy adds the address it saw after what the visitor wrote" grep -qx "seen=198.51.100.66, 127.0.0.1" "$log"
check "and gives it alone when the visitor wrote none" grep -qxE "seen=,? ?127.0.0.1" "$log"

echo "What is on from the start"
# The questions alone, in a terminal of their own: the keys arrive as if somebody pressed them.
{
  sed -n '/^FEATURES="/,/"$/p;/^can_ask()/p;/^ask() /,/^}/p;/^F_ID=/,/^number_features()/p' deploy/install/install.sh | sed '$d'
  sed -n '/^number_features() /,/^}/p' deploy/install/install.sh
  cat <<'EOF'
B="" D="" N="" YES=0 SANDBOX_ON=1 INSTALL_FEATURES="" INSTALL_NO_FEATURES=""
say() { printf '%s\n' "$*"; }
step() { say "$*"; }
env_put() { say "set: $1=$2"; }
before="$(stty -g </dev/tty)"
features 1
[ "$(stty -g </dev/tty)" = "$before" ] && say "the terminal is as it was"
EOF
} >"$tmp/features.sh"
answers() { # terminal, keys
  printf '%b' "$2" | TERM="$1" script -qec "stty rows 24 cols 80; bash -eu '$tmp/features.sh'" /dev/null >"$log" 2>&1
}
answers xterm '1\n'
check "keeping the choices of Bragnan writes nothing" quiet_about "set:"
answers xterm '2\n\033[B \033[B\033[B\033[B\033[B\033[B \n'
check "a list is ticked with the arrows and the space bar" says "set: BRAGNAN_INSTALL_FEATURES=browser,-wake_phrase"
check "and leaves the terminal as it was" says "the terminal is as it was"
answers dumb '2\n2 7\n\n'
check "a terminal that cannot draw it has numbers instead" says "set: BRAGNAN_INSTALL_FEATURES=browser,-wake_phrase"

echo "The images of earlier versions"
# The function alone, with a docker that has these images and these containers. The job of an update is a container
# without a project.
{
  sed -n '/^old_images() /,/^}/p' deploy/install/install.sh
  cat <<'EOF'
project() { echo bragnan; }
docker() {
  case "$1" in
    ps)
      if [ "$4" = '{{.Image}}' ]; then
        printf '%s\n' ghcr.io/o/bragnan-server:0.10.0 ghcr.io/o/bragnan-server:0.9.0 ghcr.io/o/bragnan-web:0.8.1
      else
        printf '%s\n' "bragnan ghcr.io/o/bragnan-server:0.10.0" " ghcr.io/o/bragnan-server:0.9.0" "second ghcr.io/o/bragnan-web:0.8.1"
      fi ;;
    image) printf '%s\n' ghcr.io/o/bragnan-server:0.10.0 ghcr.io/o/bragnan-server:0.9.0 ghcr.io/o/bragnan-sandbox-browser:0.9.0 \
      ghcr.io/o/bragnan-sandbox-browser:0.8.1 ghcr.io/o/bragnan-web:0.7.0 ghcr.io/o/bragnan-web:0.11.0 ghcr.io/o/bragnan-web:latest \
      ghcr.io/o/bragnan-web:0.10.0-beta.1 ghcr.io/other/bragnan-web:0.9.0 ghcr.io/o/else:0.9.0 bragnan-server:0.9.0 'postgres:18' '<none>:<none>' ;;
  esac
}
SERVER_CHOSEN="$1" VERSION_CHOSEN=0.10.0
old_images
EOF
} >"$tmp/old-images.sh"
bash -eu "$tmp/old-images.sh" ghcr.io/o/bragnan-server >"$log" 2>&1
check "an update lets go of the earlier versions, not of what a container uses or another Bragnan runs" test "$(tr '\n' ' ' <"$log")" = \
  "ghcr.io/o/bragnan-sandbox-browser:0.9.0 ghcr.io/o/bragnan-web:0.7.0 "
bash -eu "$tmp/old-images.sh" bragnan-server >"$log" 2>&1
check "images built on the server stay: nothing could bring them back" test ! -s "$log"

echo "A copy piped from curl"
cp "$tmp/install.sh" "$tmp/www/install.sh"
(cd "$tmp/www" && sha256sum install.sh >SHA256SUMS)
in_container -- '{ cat /fake/install.sh; echo "writer=$?" >&2; } | bash -s -- help; echo "exit=$?"'
check "it runs the release's installer" says "Usage: install.sh"
check "and reads all of the piped copy: curl has no error to print" says "writer=0"
in_container -- 'head -c 40000 /fake/install.sh | bash -s -- help; echo "exit=$?"'
check "a copy cut short runs nothing" quiet_about "Usage: install.sh"
check "and fails" quiet_about "exit=0"
c_ok "the installer handles what goes wrong"
