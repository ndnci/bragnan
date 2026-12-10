#!/usr/bin/env bash
# Builds the files attached to a release, with the release's version and addresses filled in:
#
#   install.sh                       the installer (docs/operations/install.md)
#   bragnan-deploy-<v>.tar.gz        bragnan-deploy-<v>/{compose.yml,Caddyfile,initdb/,install.sh}
#   bragnan-coolify-<v>.yaml         the Coolify template
#   bragnan-dokploy-<v>.tar.gz       the Dokploy template folder
#   bragnan-openship-<v>.json        the OpenShip template
#   SHA256SUMS                       every file of the folder, including any added before
#
#   scripts/release-assets.sh 0.2.0 [--repository owner/name] [--out DIR]
#
# The repository comes from --repository, $GITHUB_REPOSITORY or the origin remote; images are
# ghcr.io/<owner>/bragnan-*. Archives are reproducible: same commit, same bytes.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"

version="" repository="${GITHUB_REPOSITORY:-}" out="" server="${GITHUB_SERVER_URL:-https://github.com}"
while [ $# -gt 0 ]; do
  case "$1" in
    --repository) repository="$2"; shift ;;
    --out) out="$2"; shift ;;
    -*) die "unknown option $1" ;;
    *) version="${1#v}" ;;
  esac
  shift
done
SEMVER='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z.-]+)?$'
[[ "$version" =~ $SEMVER ]] || die "usage: $0 X.Y.Z[-pre] [--repository owner/name] [--out DIR]"
code_version="$(awk -F'"' '/^\[workspace.package\]/ { p = 1 } p && /^version = / { print $2; exit }' Cargo.toml)"
[ "$version" = "$code_version" ] || die "the code is at version $code_version, not $version (scripts/release-prepare.sh)"
if [ -z "$repository" ]; then
  repository="$(git remote get-url origin 2>/dev/null | sed -E 's#^(git@[^:]+:|https?://[^/]+/)##; s#\.git$##')"
fi
[[ "$repository" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || die "no repository (owner/name): give --repository"
owner="${repository%%/*}"
owner="${owner,,}"
out="${out:-dist/release/v$version}"

REPOSITORY_URL="$server/$repository"
RELEASE_BASE="$REPOSITORY_URL/releases/download"
IMAGE_PREFIX="ghcr.io/$owner"
# Archive dates come from the release commit, so that rebuilding gives the same bytes.
SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}"

mkdir -p "$out"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fill() { # source, destination
  sed -e "s#@VERSION@#$version#g" -e "s#@RELEASE_BASE@#$RELEASE_BASE#g" \
    -e "s#@IMAGE_PREFIX@#$IMAGE_PREFIX#g" -e "s#@REPOSITORY_URL@#$REPOSITORY_URL#g" "$1" >"$2"
  if grep -qE '@(VERSION|RELEASE_BASE|IMAGE_PREFIX|REPOSITORY_URL)@' "$2"; then die "placeholder left in $2"; fi
}
archive() { # folder (relative to $work), destination
  tar -C "$work" --sort=name --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner \
    --mode='u+rwX,go+rX,go-w' -cf - "$1" | gzip -n -9 >"$2"
}

deploy="bragnan-deploy-$version"
mkdir -p "$work/$deploy"
cp deploy/compose/compose.yml deploy/compose/Caddyfile "$work/$deploy/"
cp -R deploy/compose/initdb "$work/$deploy/initdb"
fill deploy/install/install.sh "$work/$deploy/install.sh"
chmod 755 "$work/$deploy/install.sh"
cp "$work/$deploy/install.sh" "$out/install.sh"
archive "$deploy" "$out/$deploy.tar.gz"

fill deploy/platforms/coolify/bragnan.yaml "$out/bragnan-coolify-$version.yaml"
fill deploy/platforms/openship/bragnan.json "$out/bragnan-openship-$version.json"
mkdir -p "$work/bragnan-dokploy-$version"
for f in docker-compose.yml template.toml meta.json; do
  fill "deploy/platforms/dokploy/bragnan/$f" "$work/bragnan-dokploy-$version/$f"
done
cp deploy/platforms/dokploy/bragnan/bragnan.png "$work/bragnan-dokploy-$version/"
archive "bragnan-dokploy-$version" "$out/bragnan-dokploy-$version.tar.gz"

files="$(cd "$out" && find . -maxdepth 1 -type f ! -name SHA256SUMS ! -name '*.sigstore.json' -printf '%f\n' | LC_ALL=C sort)"
(cd "$out" && xargs sha256sum <<<"$files" >"$work/SHA256SUMS") && mv "$work/SHA256SUMS" "$out/SHA256SUMS"
c_ok "release files for v$version in $out ($repository, images $IMAGE_PREFIX)"
