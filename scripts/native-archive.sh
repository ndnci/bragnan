#!/usr/bin/env bash
# Makes the file an install without containers downloads (ADR-0262): one folder with everything a version needs.
# It is taken out of images that are already built; nothing is compiled again.
#   scripts/native-archive.sh ALL_IN_ONE_IMAGE MANAGER_IMAGE FILE.tar.gz
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"
[ $# = 3 ] || die "usage: scripts/native-archive.sh ALL_IN_ONE_IMAGE MANAGER_IMAGE FILE.tar.gz"
aio="$1" manager="$2" out="$(realpath -m "$3")"
work="$(mktemp -d "${OUT_TMP:-$(dirname "$out")}/native.XXXXXX")"
made=()
cleanup() {
  [ "${#made[@]}" = 0 ] || docker rm "${made[@]}" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT
root="$work/root"
mkdir "$root"

made+=("$(docker create "$aio")")
# What only a container needs: its first process, and the scripts that read /data.
# Anchored: these are folders of the root, not every folder of that name in it.
docker export "${made[0]}" | tar -C "$root" -xf - --no-same-owner --anchored \
  --exclude='dev/*' --exclude='proc/*' --exclude='sys/*' --exclude='.dockerenv' --exclude='data/*' \
  --exclude='command' --exclude='package' --exclude='init' --exclude='etc/s6-overlay' \
  --exclude='usr/local/bin/bragnan*' --exclude='usr/local/share/bragnan/*.sh' \
  --exclude='var/cache/*' --exclude='var/lib/apt/*' --exclude='var/log/*'
made+=("$(docker create "$manager")")
docker cp -q "${made[1]}:/usr/local/bin/bragnan-manager" "$root/usr/local/lib/bragnan/bragnan-manager"
mkdir -p "$root/usr/local/libexec/docker/cli-plugins"
docker cp -q "${made[1]}:/usr/local/libexec/docker/cli-plugins/docker-compose" "$root/usr/local/libexec/docker/cli-plugins/"

install -m 755 deploy/native/bragnan-native "$root/usr/local/bin/bragnan-native"
install -m 755 deploy/native/native-database.sh deploy/compose/initdb/01-roles.sh "$root/usr/local/share/bragnan/"
# Where a unit puts what the service is given.
mkdir -p "$root"/{dev,proc,sys,run/secrets/bragnan,run/postgresql,tmp,var/lib/bragnan,var/lib/postgresql/data,app/apps/web/.next/cache}
for f in hosts resolv.conf; do : >"$root/etc/$f"; done
chmod -R u+rwX,go+rX,go-w "$root"
for f in app/apps/web/server.js usr/local/bin/node usr/lib/postgresql/17/bin/postgres usr/local/lib/bragnan/bragnan-api; do
  [ -e "$root/$f" ] || die "$f is missing from the images"
done
tar -C "$root" --sort=name --owner=0 --group=0 --numeric-owner -cf - . | gzip -6 >"$out"
(cd "$(dirname "$out")" && sha256sum "$(basename "$out")" >"$(basename "$out").sha256")
c_ok "$out ($(du -h "$out" | cut -f1), $(du -sh "$root" | cut -f1) unpacked)"
