#!/usr/bin/env bash
# cspell:ignore Ijoi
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
  info) [ -z "${FAKE_DOCKER_OFF:-}" ] ;;
  "context inspect "*) echo "unix://${FAKE_ROOTLESS:-/var/run/docker.sock}" ;;
  "compose version --short") echo 2.40.0 ;;
  "version "*) echo 29.0.0 ;;
  # The sandbox of a machine: nothing there until it is started, and it is well at once.
  "container inspect "*) [ -e /run/machine ] ;;
  *" bragnan-sandbox code "*) echo "docker $*" >>/tmp/calls; echo bgm_the-code-of-this-machine ;;
  *" --name bragnan-sandbox-machine "*) echo "docker $*" >>/tmp/calls; touch /run/machine ;;
  "stop "* | "rm bragnan-sandbox-machine") echo "docker $*" >>/tmp/calls; [ "$1" = stop ] || rm /run/machine ;;
  "inspect --format {{.State"*) echo "${FAKE_MACHINE:-running healthy}" ;;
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

echo "The sandbox of another machine"
machine="/fake/install.sh machine --install-deps"
calls='echo "exit=$?"; cat /tmp/calls; cat /opt/bragnan-machine/.machine'
in_container -- "$machine --name Workshop --address 203.0.113.7 </dev/null; $calls"
check "it starts" says "exit=0"
check "gives its code" says "bgm_the-code-of-this-machine"
check "made for its name and its address" says "bragnan-sandbox code Workshop 203.0.113.7"
check "listens where the address says" says "-p 8443:8443"
check "under gVisor" says "BRAGNAN_SANDBOX_RUNTIME=runsc"
check "with the images of this release" says "bragnan-sandbox-runtime:9.9.9"
check "and says which server to let in" says "The server of Bragnan has to reach 203.0.113.7 on port 8443"
in_container -- "$machine --name Workshop --address big.example.org:9443 --bind 10.0.0.5 </dev/null >/dev/null; $machine </dev/null; $calls"
check "run again, it keeps its name and its address" test "$(grep -c "bragnan-sandbox code Workshop big.example.org:9443" "$log")" = 2
check "and where it listens" test "$(grep -c -- "-p 10.0.0.5:9443:8443" "$log")" = 2
check "the one before is stopped first" says "docker stop --time 30 bragnan-sandbox-machine"
check "the code before still opens it" quiet_about "big.example.org:9443 new"
in_container -- "$machine --name Workshop --address 203.0.113.7 --new-code </dev/null; $calls"
check "unless another one is asked for" says "bragnan-sandbox code Workshop 203.0.113.7 new"
in_container -- "$machine </dev/null; echo exit=\$?"
check "without an address and without a terminal, it asks for one" says "Give --address"
check "and does nothing" says "exit=1"
in_container "FAKE_MACHINE=restarting" -- "$machine --address 203.0.113.7 </dev/null; echo exit=\$?"
check "one that does not start is said" says "the sandbox does not start (restarting)"
check "with no code to paste" quiet_about "bgm_"
in_container -- "touch /run/machine; /fake/install.sh machine remove --yes </dev/null; echo exit=\$?; cat /tmp/calls"
check "removed, its container goes" says "docker rm bragnan-sandbox-machine"
check "and what stays is said" says "rm -rf /opt/bragnan-machine"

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

echo "Podman"
mkdir -p "$tmp/podman"
cat >"$tmp/podman/podman" <<'EOF'
#!/bin/bash
case "$*" in
  "info --format {{.Host.NetworkBackend}}") echo netavark ;;
  info) ;;
  "version --format {{.Client.Version}}") echo "${FAKE_PODMAN:-5.4.2}" ;;
  "compose version --short") echo 5.8.1 ;;
  "inspect --format {{.OCIRuntime}}"*) echo "${FAKE_GIVES:-runsc}" ;;
  "container inspect "*) [ -e /run/machine ] ;;
  "inspect --format {{.State"*) echo "running healthy" ;;
  *" bragnan-sandbox code "*) echo bgm_the-code-of-this-machine ;;
  *" --name bragnan-sandbox-machine "*) echo "podman $*" >>/tmp/calls; touch /run/machine ;;
  *) echo "podman $*" >>/tmp/calls ;;
esac
EOF
printf '#!/bin/bash\necho "systemctl $*" >>/tmp/calls\n' >"$tmp/podman/systemctl"
chmod 755 "$tmp/podman/"*
# This computer has everything the other tests have, except Docker.
# shellcheck disable=SC2016 # expanded in the container
only='mkdir -p /tmp/bin /run/systemd/system /etc/systemd/system /usr/libexec/podman; ln -s /fake/bin/* /tmp/bin/; rm /tmp/bin/docker; ln -s /fake/podman/* /tmp/bin/
for f in catatonit aardvark-dns; do cp /bin/true /usr/libexec/podman/$f; done; export PATH="/tmp/bin:${PATH#*:}";'
# shellcheck disable=SC2016 # expanded in the container
units='for f in /etc/systemd/system/bragnan-*; do echo "unit: $f"; cat "$f"; done'
in_container -- "$only $machine --name Workshop --address 203.0.113.7 </dev/null; $calls; $units"
check "it is taken when it is there and Docker is not" says "BRAGNAN_ENGINE=podman"
check "its own service gives gVisor to whatever asks it" says "podman --runtime runsc system service"
check "a container of that service is really started" says "podman start --attach bragnan-gvisor-proof"
check "and removed with the volume its image asks for" says "podman rm -f -v bragnan-gvisor-proof"
check "the sandbox has that service, not Podman's usual one" says "-v /run/bragnan/sandbox-engine.sock:/var/run/docker.sock"
check "one that keeps failing is not started without end" says "--restart on-failure:50"
check "and starts again with the machine" says "systemctl enable bragnan-sandbox-machine.service"
check "it works" says "bgm_the-code-of-this-machine"
in_container FAKE_GIVES=crun -- "$only $machine --name Workshop --address 203.0.113.7 </dev/null; cat /tmp/calls"
check "a Podman that gives something else than gVisor is refused, whatever it says" says "gave its containers crun instead of gVisor"
check "and nothing is started" quiet_about "bragnan-sandbox-machine -"
in_container FAKE_PODMAN=4.3.1 -- "$only $machine --address 203.0.113.7 </dev/null; echo exit=\$?"
check "one that is too old is said" says "Podman 4.3.1 is too old"
check "and stops there" says "exit=1"
in_container -- "$machine --name Workshop --address 203.0.113.7 </dev/null; $calls"
check "with Docker there, nothing changes" says "BRAGNAN_ENGINE=docker"
in_container -- "$machine --name Workshop --address 203.0.113.7 </dev/null >/dev/null 2>&1; $only $machine --engine podman </dev/null; echo exit=\$?"
check "an engine is not changed under what it runs" says "runs on docker, and its data is in the volumes of docker"
# What an image says of its health, compose.yml says as well: Podman does not read the first.
python3 -I - <<'EOF' >"$log" 2>&1
import json, re, sys
compose = open("deploy/compose/compose.yml").read()
wrong = []
for service, image in {"api": "server", "web": "web", "voice": "voice", "tunnels": "tunnels"}.items():
    said = re.search(r"^HEALTHCHECK (.*?)\\?\s*CMD (\[[^\n]*\])$", open(f"deploy/docker/{image}.Dockerfile").read(), re.M | re.S)
    asked = {k.replace("-", "_"): v for k, v in re.findall(r"--([a-z-]+)=(\S+)", said[1])}
    block = re.search(rf"^  {service}:\n(.*?)(?=^  \S|\Z)", compose, re.M | re.S)[1]
    here = re.search(r"^    healthcheck:\n((?:      .*\n)+)", block, re.M)
    # The command may be on several lines, with a comma after its last word.
    test = re.search(r"^      test:\s*(\[.*?\])$", here[1], re.M | re.S) if here else None
    given = dict(re.findall(r"^      (\w+): (\S+)$", here[1].replace(test[0], ""), re.M)) if test else {}
    test = json.loads(re.sub(r",\s*\]$", "]", test[1])) if test else []
    if test[1:] != json.loads(said[2]) or given != asked:
        wrong.append(f"{service}: {test} {given}, its image: {said[2]} {asked}")
print("\n".join(wrong) or "the same")
EOF
check "what compose.yml says of a service's health is what its image says" says "the same"

echo "A PC"
# The kernel and the system are said by uname; systemd by a folder.
stand_in uname <<'EOF'
#!/bin/bash
case "$1" in
  -s) echo "${FAKE_SYSTEM:-Linux}" ;;
  -r) echo "${FAKE_KERNEL:-6.12.0}" ;;
  *) exec /usr/bin/uname "$@" ;;
esac
EOF
wsl2="FAKE_KERNEL=6.6.87.2-microsoft-standard-WSL2"
pc="/fake/install.sh check </dev/null; echo exit=\$?"
in_container FAKE_SYSTEM=Darwin -- "$pc"
check "on a Mac, it stops at once" says "exit=1"
check "and says where its own way is" says "/operations/install-mac"
in_container FAKE_SYSTEM=MINGW64_NT-10.0-26100 -- "$pc"
check "in Git Bash, it says where the way of Windows is" says "/operations/install-windows"
in_container "$wsl2" -- "mkdir -p /run/systemd/system; $pc"
check "in WSL 2, it goes on" says "Windows, in WSL 2"
check "and finds nothing wrong with it" quiet_about "systemd is off"
in_container "$wsl2" FAKE_DOCKER_OFF=1 -- "$pc"
check "without systemd nor Docker, it says how to turn it on" says "systemd=true in /etc/wsl.conf"
check "and its last line, which the app shows, says it too" \
  grep -qE '^error: to fix before installing: systemd is off' "$log"
in_container "$wsl2" -- "$pc"
check "where Docker answers without it (the manager, Docker Desktop), it goes on" says "ready to install"
check "and says nothing of systemd" quiet_about "systemd is off"
in_container FAKE_KERNEL=4.4.0-26100-Microsoft WSL_DISTRO_NAME=Ubuntu -- "mkdir -p /run/systemd/system; $pc"
check "WSL 1 is refused, with the command that moves it" says "wsl --set-version Ubuntu 2"
in_container -- "$pc"
check "a Linux computer hears nothing of Windows" quiet_about "WSL"
rm "$tmp/bin/uname"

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
echo "A way in without an open port"
# An install that runs, whose docker answers like one where the tunnel never connects.
mkdir -p "$tmp/way"
cat >"$tmp/way/docker" <<'EOF'
#!/bin/bash
case "$*" in
  "compose config --images") echo pgvector/pgvector:test ;;
  "compose ps "*) echo c1 c2 ;;
  "inspect --format {{.Name}}"*) printf '%s\n' "/bragnan-web-1 running ${FAKE_WEB:-healthy}" "/bragnan-way-in-cloudflare-1 restarting none" ;;
  "run --rm -i --read-only"*tailscaled*)
    key="$(cat)"
    echo "docker $*" | grep -vE '^( |$)' >>/tmp/calls
    echo "signed in with: ${key:-a link}" >>/tmp/calls
    [ -z "${FAKE_REFUSED:-}" ] || { echo "backend error: invalid key" >&2; exit 1; }
    printf 'name bragnan.tail1234.ts.net\n%s' "${FAKE_EXPIRES:+expires $FAKE_EXPIRES}" ;;
  "run --rm --network none --user 0 -i "*) echo "kept: $(cat)" >>/tmp/calls ;;
  "run "* | "compose "*) echo "docker $*" >>/tmp/calls ;;
esac
EOF
cat >"$tmp/way/curl" <<'EOF'
#!/bin/bash
[ -n "${FAKE_ANSWERS:-}" ]
EOF
printf '#!/bin/bash\n' >"$tmp/way/sleep"
chmod 755 "$tmp/way"/*
cp deploy/compose/compose.yml "$tmp/way/compose.yml"
printf 'tskey-auth-one-use\n' >"$tmp/way/key"
printf 'cloudflared service install eyJhIjoiMTIzNDU2Nzg5MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIiLCJ0IjoiYWJjIn0=\n' >"$tmp/way/token"
# shellcheck disable=SC2016 # expanded by the shell that runs it
way='export PATH=/fake/way:$PATH; mkdir -p /opt/bragnan; cp /fake/way/compose.yml /opt/bragnan/; touch /tmp/calls
printf "%s\n" COMPOSE_PROJECT_NAME=bragnan BRAGNAN_PUBLIC_URL=http://127.0.0.1:3000 BRAGNAN_HTTP_PORT=3000 COMPOSE_PROFILES=manager,tls >/opt/bragnan/.env
go() { /fake/install.sh way-in "$@" --yes </dev/null; echo "exit=$?"; }; '
seen='; cat /opt/bragnan/.env /tmp/calls; ls /opt/bragnan'

in_container FAKE_EXPIRES=2027-06-24 -- "$way go tailscale --key-file /fake/way/key $seen"
check "Tailscale gives the address of Bragnan" says "BRAGNAN_PUBLIC_URL=https://bragnan.tail1234.ts.net"
check "its service is on, and Caddy off" says "COMPOSE_PROFILES=manager,way-in-tailscale"
check "the key signs in once" says "signed in with: tskey-auth-one-use"
check "and is not on a command line, nor kept" test "$(grep -c tskey- "$log")" = 1
check "only the person's devices reach it" says "HOW=serve"
check "the day the sign-in ends is said" says "signs this machine out on 2027-06-24"
check "a way in that does not connect stops nothing" says "exit=0"

in_container FAKE_ANSWERS=1 -- "$way go tailscale --public --key-file /fake/way/key $seen"
check "opened to anyone, it is Funnel" says "HOW=funnel"
check "and Bragnan knows it" says "BRAGNAN_WAY_IN=tailscale-public"

in_container FAKE_REFUSED=1 -- "$way go tailscale --key-file /fake/way/key $seen"
check "a refused key stops there" says "exit=1"
check "with what Tailscale said" says "backend error: invalid key"
check "and nothing changed" says "BRAGNAN_PUBLIC_URL=http://127.0.0.1:3000"

in_container -- "$way go cloudflare --domain Home.example.org --key-file /fake/way/token $seen"
check "the token is taken out of the command Cloudflare shows" says "kept: eyJhIjoi"
check "the address is the one asked for" says "BRAGNAN_PUBLIC_URL=https://home.example.org"
check "a route that is missing is said" says "home.example.org has to go to http://web:3000"

in_container FAKE_WEB=unhealthy -- "$way go cloudflare --domain home.example.org --key-file /fake/way/token $seen"
check "when Bragnan does not start this way, it goes back" says "BRAGNAN_PUBLIC_URL=http://127.0.0.1:3000"
check "and says so" says "exit=1"

in_container FAKE_ANSWERS=1 -- "$way go cloudflare --domain home.example.org --key-file /fake/way/token; go tailscale --key-file /fake/way/key; go off $seen"
check "from one way in to another, the token of the first goes" says "-rf /w/cloudflare"
check "off, the address is the one there was before both" says "Bragnan answers at http://127.0.0.1:3000"
check "with no service left" says "COMPOSE_PROFILES=manager"
check "and the machine signed out" says "way-in-tailscale tailscale --socket=/tmp/tailscaled.sock logout"
check "no copy of the settings stays" quiet_about ".env.before-"

in_container FAKE_ANSWERS=1 -- "$way sed -i 's#http://127.0.0.1:3000#https://ai.example.org#' /opt/bragnan/.env; echo BRAGNAN_DOMAIN=ai.example.org >>/opt/bragnan/.env; go cloudflare --domain ai.example.org --key-file /fake/way/token; go off $seen"
check "Caddy comes back with its own domain" says "COMPOSE_PROFILES=manager,tls"

for bad in "ngrok" "tailscale --domain ai.example.org" "cloudflare --public" "off --key-file /fake/way/key" "tailscale --url https://ai.example.org" "cloudflare --key-file /fake/way/token"; do
  in_container -- "$way go $bad"
  check "way-in $bad is refused" says "exit=1"
done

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
# The same file for the other domains, without the certificates. The web app answers there, since it knows which domain opens a page
# of its own; what comes back from a sign-in elsewhere goes on to the main domain, and no cookie reaches the API.
{
  sed -e 's|^https:// {|http:// {|' -e '/^\ttls {/,/^\t}/d' deploy/compose/Caddyfile
  printf ':3000 {\n\trespond "web {method} {uri} cookie={header.Cookie}"\n}\n'
} >"$tmp/caddy/Caddyfile"
docker run --rm --network none --add-host web:127.0.0.1 -e BRAGNAN_DOMAIN=http://ai.example.org \
  -v "$tmp/caddy:/etc/caddy:ro" "$CADDY_IMAGE" sh -c '
    caddy start --config /etc/caddy/Caddyfile >/dev/null 2>&1
    ask() { { printf "GET %s HTTP/1.0\r\nHost: trip.example.org\r\nCookie: a=b\r\n\r\n" "$1"; sleep 1; } | nc -w 5 127.0.0.1 80 | tr -d "\r" | grep -E "^(web|Location:)"; echo; }
    ask /; ask /_next/static/a.js; ask "/api/v1/files/signed/1?sig=2"; ask "/api/v1/oauth/callback?code=1"' >"$log" 2>&1 || true
check "a page of another domain is answered by the web app" grep -qx "web GET / cookie=a=b" "$log"
check "with what it is made of" grep -qx "web GET /_next/static/a.js cookie=a=b" "$log"
check "its pictures come without the cookies" grep -qx "web GET /api/v1/files/signed/1?sig=2 cookie=" "$log"
check "a sign-in elsewhere comes back to the main domain" grep -qx "Location: http.*ai.example.org/api/v1/oauth/callback?code=1" "$log"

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

echo "Going back to the version before"
# Real containers, of a project of its own: one that fails and is started again, one that the older files do not name,
# one that never started. What Docker says of each is the point.
units="bragnan-units-$$"
trap 'docker compose -p "$units" -f "$tmp/newer.yml" down -t 0 --remove-orphans >/dev/null 2>&1 || true; rm -rf "$tmp"' EXIT
service() { printf '  %s:\n    image: %s\n    network_mode: none\n    init: true\n    restart: unless-stopped\n    command: ["sh", "-c", "%s"]\n' "$1" "$IMAGE" "$2"; }
{ echo "services:"; service postgres "sleep 600"; service api "exit 1"; service later "sleep 600"; } >"$tmp/older.yml"
{ cat "$tmp/older.yml"; service added "sleep 600"; } >"$tmp/newer.yml"
docker compose -p "$units" -f "$tmp/newer.yml" up -d postgres api added >/dev/null 2>&1
docker compose -p "$units" -f "$tmp/newer.yml" create later >/dev/null 2>&1
states() { docker ps -a --filter "label=com.docker.compose.project=$units" --format '{{.Label "com.docker.compose.service"}}={{.State}}' | sort | tr '\n' ' '; }
# What the loop saw is what counts: between two tries this service runs for an instant, and a second look could fall on it.
again=""
for _ in $(seq 60); do case "$(states)" in *api=restarting*) again=1; break ;; esac; sleep 0.25; done
check "a service that fails is being started again" test -n "$again"
{
  echo "dc() { docker compose -p $units -f $tmp/older.yml \"\$@\"; }"
  sed -n '/^stop_all_but_postgres() {/,/^}/p' "$tmp/install.sh"
  echo stop_all_but_postgres
} >"$tmp/stop-all.sh"
bash -eu -o pipefail "$tmp/stop-all.sh" >"$log" 2>&1 || die "FAILED: everything stops: $(cat "$log")"
states >"$log"
check "nothing but the database runs, or will" test "$(cat "$log")" = "added=exited api=exited later=created postgres=running "

echo "What a program that runs the installer is told"
{
  sed -n '/^tell() {/,/^}/p; /^warn() {/,/^}/p; /^fail() {/,/^}/p; /^die() {/,/^}/p; /^say() {/p; /^ok() {/p; /^setup_link() {/,/^}/p' "$tmp/install.sh"
  cat <<'EOF'
B="" G="" Y="" R="" N="" WARNINGS=() PROBLEMS=0 DIR=/opt/bragnan
dc() { printf "One-time link:\n  http://localhost:8080/setup#token=abc\n(expires in 24 hours)\n"; }
PROGRESS="$1"; tell part docker; warn "two"$'\n'"lines"; fail "no room"; setup_link; (die "nothing was changed") || true
EOF
} >"$tmp/tell.sh"
bash -eu "$tmp/tell.sh" 1 >"$log" 2>/dev/null
grep '^@bragnan ' "$log" >"$log.told"
check "the part, a warning on one line, what is wrong, the link and why it stopped" test "$(cat "$log.told")" = "@bragnan part docker
@bragnan warning two lines
@bragnan problem no room
@bragnan link http://localhost:8080/setup#token=abc
@bragnan stopped nothing was changed"
bash -eu "$tmp/tell.sh" 0 >"$log" 2>&1
check "people who run it themselves read none of these lines" quiet_about "@bragnan"

{
  sed -n '/^tell() {/,/^}/p; /^way_in_links() {/,/^}/p' "$tmp/install.sh"
  cat <<'EOF'
PROGRESS=1
login() { printf 'To authenticate, visit:\n\n\thttps://login.tailscale.com/a/1b2c\n' >&2; echo name bragnan.example.ts.net; }
{ said="$(login 2> >(way_in_links))"; } 3>&1
echo "said $said"
EOF
} >"$tmp/links.sh"
bash -eu "$tmp/links.sh" >"$log" 2>/dev/null
check "the page where Tailscale asks to sign in, apart from the name it gives" test "$(sort "$log")" = "@bragnan link https://login.tailscale.com/a/1b2c
said name bragnan.example.ts.net"

echo "Whether everything runs, on both engines"
{
  sed -n '/^states_of() {/,/^}/p; /^wait_healthy() {/,/^}/p' "$tmp/install.sh"
  cat <<'EOF'
without_containers() { return 1; }
dc() { echo id; }
sleep() { exit 9; } # it waits
docker() { printf '%s\n' "$SAYS"; }
wait_healthy 60
EOF
} >"$tmp/healthy.sh"
healthy() { SAYS="$1" bash -eu "$tmp/healthy.sh" >"$log" 2>&1; }
check "Podman's empty health of a worker started again" healthy '/api-1 running healthy|{"Test":["CMD","x"]}
/worker-1 running |{"Test":["NONE"],"Interval":30000000000}'
check "Docker's words for the same" healthy '/api-1 running healthy|{"Test":["CMD-SHELL","a | b"]}
/worker-1 running none|{"Test":["NONE"]}'
check "a service without a check, as Podman 4.9 says it" healthy '/api-1 running healthy|{"Test":["CMD","x"]}
/manager-1 running |null'
check "one that is still starting is waited for" bash -c "! SAYS='/api-1 running starting|{\"Test\":[\"CMD\",\"x\"]}' bash -eu '$tmp/healthy.sh'"

echo "What Compose says, without the words of Podman around it"
mkdir -p "$tmp/pod"
{
  sed -n '/^podman_as_docker() {/,/^}/p' "$tmp/install.sh"
  cat <<'EOF'
from_the_manager() { false; }
tmpdir() { :; }
podman_as_docker
docker compose ps
EOF
} >"$tmp/quiet.sh"
# shellcheck disable=SC2016 # the variable is for the program
printf '#!/bin/sh\ncat "$CONTAINERS_CONF_OVERRIDE"\n' >"$tmp/pod/podman"
chmod 755 "$tmp/pod/podman"
TMP="$tmp/pod" PATH="$tmp/pod:$PATH" bash -eu "$tmp/quiet.sh" >"$log" 2>&1
check "the setting that Podman 4.9 reads" says "compose_warning_logs = false"
printf 'of the person\n' >"$tmp/pod/theirs"
CONTAINERS_CONF_OVERRIDE="$tmp/pod/theirs" TMP="$tmp/pod" PATH="$tmp/pod:$PATH" bash -eu "$tmp/quiet.sh" >"$log" 2>&1
check "and theirs, when they have one" says "of the person"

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
