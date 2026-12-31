#!/usr/bin/env bash
# Tests the release tooling without publishing anything: the release files (filled, complete,
# reproducible, checksummed), the notes, and the preparation of a release in a throwaway clone of
# this repository (first release, a later one, and what is refused).
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
step_no=0
step() {
  step_no=$((step_no + 1))
  printf '\n\033[1m[%d] %s\033[0m\n' "$step_no" "$*"
}
check() { # description, then the test
  local what="$1"
  shift
  if "$@"; then c_ok "$what"; else die "FAILED: $what"; fi
}
fails() { ! "$@" >/dev/null 2>&1; }

version="$(awk -F'"' '/^\[workspace.package\]/ { p = 1 } p && /^version = / { print $2; exit }' Cargo.toml)"
repo="example-owner/bragnan"
# The project's own addresses come from these; the defaults are tested first.
unset BRAGNAN_DOCS_URL BRAGNAN_INSTALL_URL
out="$tmp/out"

step "release files for v$version"
SOURCE_DATE_EPOCH=1700000000 scripts/release-assets.sh "$version" --repository "$repo" --out "$out" >/dev/null
expected="SHA256SUMS bragnan-coolify-$version.yaml bragnan-deploy-$version.tar.gz bragnan-dokploy-$version.tar.gz bragnan-openship-$version.json install.sh"
check "the expected files, and only them" test "$(find "$out" -type f -printf '%f\n' | LC_ALL=C sort | xargs)" = "$expected"
check "SHA256SUMS lists and matches every other file" bash -c \
  "cd '$out' && sha256sum --check --quiet SHA256SUMS && test \$(wc -l <SHA256SUMS) -eq 5"
mkdir -p "$tmp/unpacked"
tar -C "$tmp/unpacked" -xzf "$out/bragnan-deploy-$version.tar.gz"
tar -C "$tmp/unpacked" -xzf "$out/bragnan-dokploy-$version.tar.gz"
check "no placeholder is left anywhere" bash -c \
  "! grep -rqE '@(VERSION|RELEASE_BASE|IMAGE_PREFIX|REPOSITORY_URL|DOCS_URL|INSTALL_URL)@' '$out'/*.sh '$out'/*.yaml '$out'/*.json '$tmp/unpacked'"
check "the bundle holds the deployment files under one folder" test \
  "$(tar -tzf "$out/bragnan-deploy-$version.tar.gz" | grep -v '/$' | LC_ALL=C sort | grep -v '/initdb/' | xargs)" = \
  "bragnan-deploy-$version/Caddyfile bragnan-deploy-$version/compose.yml bragnan-deploy-$version/install.sh"
check "the bundle has the database init scripts" bash -c \
  "diff -r deploy/compose/initdb '$tmp/unpacked/bragnan-deploy-$version/initdb'"
check "the installer in the bundle is the one published beside it" \
  cmp "$out/install.sh" "$tmp/unpacked/bragnan-deploy-$version/install.sh"
check "the installer knows its version, release address and images" bash -c "
  grep -qx 'INSTALLER_VERSION=\"$version\"' '$out/install.sh' &&
  grep -qx 'RELEASE_BASE_DEFAULT=\"https://github.com/$repo/releases/download\"' '$out/install.sh' &&
  grep -qx 'IMAGE_PREFIX_DEFAULT=\"ghcr.io/example-owner\"' '$out/install.sh' &&
  grep -qx 'DOCS_URL=\"https://example-owner.github.io/bragnan\"' '$out/install.sh'"
check "without the project's addresses, the templates link to the GitHub Pages documentation" bash -c "
  head -1 '$out/bragnan-coolify-$version.yaml' | grep -qx '# documentation: https://example-owner.github.io/bragnan/operations/platforms'"
BRAGNAN_DOCS_URL=https://docs.example.org/ BRAGNAN_INSTALL_URL=https://get.example.org SOURCE_DATE_EPOCH=1700000000 \
  scripts/release-assets.sh "$version" --repository "$repo" --out "$tmp/brand" >/dev/null
check "with them, the installer and the templates link to the project's documentation" bash -c "
  grep -qx 'DOCS_URL=\"https://docs.example.org\"' '$tmp/brand/install.sh' &&
  head -1 '$tmp/brand/bragnan-coolify-$version.yaml' | grep -qx '# documentation: https://docs.example.org/operations/platforms'"
check "an address that is not https is refused" fails env BRAGNAN_DOCS_URL=http://docs.example.org \
  scripts/fill-template.sh --version "$version" --repository-url "https://github.com/$repo" deploy/install/install.sh
check "the installer is valid shell and runs" bash -c "bash -n '$out/install.sh' && bash '$out/install.sh' help >/dev/null"
# Coolify and Dokploy take the version from BRAGNAN_VERSION, the release's by default.
check "the templates point at the release's images" bash -c "
  grep -qF 'ghcr.io/example-owner/bragnan-server:\${BRAGNAN_VERSION:-$version}' '$out/bragnan-coolify-$version.yaml' &&
  grep -qF 'ghcr.io/example-owner/bragnan-server:$version' '$out/bragnan-openship-$version.json' &&
  grep -qF 'ghcr.io/example-owner/bragnan-web:\${BRAGNAN_VERSION:-$version}' '$tmp/unpacked/bragnan-dokploy-$version/docker-compose.yml'"
check "the templates still parse (YAML, JSON, TOML)" python3 -c "
import json, sys, tomllib, yaml
d = sys.argv[1]
yaml.safe_load(open(f'$out/bragnan-coolify-$version.yaml'))
yaml.safe_load(open(f'{d}/docker-compose.yml'))
json.load(open(f'$out/bragnan-openship-$version.json'))
meta = json.load(open(f'{d}/meta.json'))
assert meta['version'] == '$version' and meta['links']['github'] == 'https://github.com/$repo', meta
tomllib.load(open(f'{d}/template.toml', 'rb'))
" "$tmp/unpacked/bragnan-dokploy-$version"
SOURCE_DATE_EPOCH=1700000000 scripts/release-assets.sh "$version" --repository "$repo" --out "$tmp/again" >/dev/null
check "building again gives the same bytes" cmp "$out/SHA256SUMS" "$tmp/again/SHA256SUMS"
check "files added before are listed too (the browser extension)" bash -c "
  mkdir -p '$tmp/more' && echo zip >'$tmp/more/bragnan-extension-$version-chrome.zip' &&
  scripts/release-assets.sh '$version' --repository '$repo' --out '$tmp/more' >/dev/null &&
  grep -q ' bragnan-extension-$version-chrome.zip\$' '$tmp/more/SHA256SUMS'"
# One command installs the client anywhere: the names are what `uname` says (docs/guide/terminal.md).
check "the terminal client has the names the guide downloads" bash -c "
  for c in Linux-x86_64 Linux-aarch64 Darwin-x86_64 Darwin-arm64; do
    grep -q \"computer=\$c ;;\" scripts/terminal-binary.sh || exit 1
  done
  grep -qF 'bragnan-terminal-\$(uname -s)-\$(uname -m).tar.gz' docs/guide/terminal.md"
check "a version other than the code's is refused" fails scripts/release-assets.sh 9.9.9 --repository "$repo" --out "$tmp/x"
check "a version that is not semver is refused" fails scripts/release-assets.sh 1.2 --repository "$repo" --out "$tmp/x"

step "release notes"
scripts/release-notes.sh "v$version" --repository "$repo" >"$tmp/notes.md"
# Since the first commit, so that features are there whatever the latest release (a patch release
# may have none since the previous tag).
root="$(git rev-list --max-parents=0 HEAD | tail -n 1)"
scripts/release-notes.sh "v$version" "$root" --repository "$repo" >"$tmp/notes-all.md"
check "commits grouped by kind" grep -q '<summary>Features</summary>' "$tmp/notes-all.md"
check "how to install this version" grep -q "curl -fsSL https://github.com/$repo/releases/download/v$version/install.sh | sudo bash" "$tmp/notes.md"
check "no fallback block without a short address" fails grep -q '<summary>.* does not answer?</summary>' "$tmp/notes.md"
BRAGNAN_INSTALL_URL=https://get.example.org BRAGNAN_DOCS_URL=https://docs.example.org \
  scripts/release-notes.sh "v$version" --repository "$repo" >"$tmp/notes-brand.md"
check "the short address leads, with the release's own installer as the fallback" bash -c "
  grep -q 'curl -fsSL https://get.example.org | sudo bash' '$tmp/notes-brand.md' &&
  grep -q '<summary>get.example.org does not answer?</summary>' '$tmp/notes-brand.md' &&
  grep -q 'curl -fsSL https://github.com/$repo/releases/download/v$version/install.sh | sudo bash' '$tmp/notes-brand.md' &&
  grep -q 'documentation: https://docs.example.org' '$tmp/notes-brand.md'"
check "how to check the files and the images" bash -c "
  grep -q 'cosign verify-blob SHA256SUMS --bundle SHA256SUMS.sigstore.json' '$tmp/notes.md' &&
  grep -q 'gh attestation verify install.sh --repo $repo' '$tmp/notes.md' &&
  grep -q 'workflows/release.yml@refs/tags/v$version' '$tmp/notes.md'"

step "pictures of the notes"
check "they are read, marked, gathered and listed as they should" python3 scripts/test-release-pictures.py

step "preparing releases in a throwaway clone"
git clone -q "$BRAGNAN_ROOT" "$tmp/repo"
# The scripts as they are in the working tree, so that uncommitted changes are tested too.
cp scripts/lib.sh scripts/release-prepare.sh scripts/release-assets.sh scripts/release-notes.sh scripts/release-pictures.py "$tmp/repo/scripts/"
cd "$tmp/repo"
# The clone plays a repository before its first release, whatever this one has published: no
# tags, and a changelog (this one's introduction) whose Unreleased section has the first version.
git tag -l | xargs -r git tag -d >/dev/null
{
  awk '/^## Unreleased/ { exit } { print }' "$BRAGNAN_ROOT/CHANGELOG.md"
  printf '## Unreleased\n\nThe first version, not yet released.\n\n### Assistant\n\n- Runs streamed as typed steps.\n'
} >CHANGELOG.md
rm -rf changes && mkdir changes && cp "$BRAGNAN_ROOT/changes/README.md" changes/
gitc() { git -c user.name=Test -c user.email=test@example.test "$@"; }
git add -A scripts CHANGELOG.md changes
gitc commit -qm "chore: the scripts under test" --allow-empty
prettier="$BRAGNAN_ROOT/node_modules/.bin/prettier"

echo "x" >>README.md
check "a working tree with changes is refused" fails scripts/release-prepare.sh "$version"
git checkout -q README.md
check "an older version is refused" fails scripts/release-prepare.sh 0.0.1
scripts/release-prepare.sh "$version" >"$tmp/prepare.log"
check "the first release keeps the code's version and only touches the changelog" \
  test "$(git status --porcelain | xargs)" = "M CHANGELOG.md"
check "the changelog has the version's section and a new empty Unreleased" bash -c "
  grep -q '^## $version — [0-9]\{4\}-[0-9][0-9]-[0-9][0-9]\$' CHANGELOG.md &&
  awk '/^## Unreleased/ { getline; getline; print; exit }' CHANGELOG.md | grep -qx 'Nothing yet.' &&
  ! grep -q 'not yet released' CHANGELOG.md"
if [ -x "$prettier" ]; then
  check "the changelog stays formatted" "$prettier" --check --log-level warn CHANGELOG.md
else
  c_warn "prettier is not installed here (pnpm install): the changelog format is not checked"
fi
check "it says what to run next, and ran none of it" bash -c "
  grep -q 'git tag -a v$version' '$tmp/prepare.log' && ! git rev-parse -q --verify refs/tags/v$version"
gitc commit -qam "chore(release): v$version"
gitc tag -a "v$version" -m "v$version"
check "a released version cannot be prepared again" fails scripts/release-prepare.sh "$version"
next="$(echo "$version" | awk -F. '{ printf "%d.%d.0", $1, $2 + 1 }')"
check "nothing in Unreleased: refused" fails scripts/release-prepare.sh "$next"
echo "- Something better." >changes/better.md
printf '### Pages\n- A page.\n' >changes/page.md
printf '### Pages\n- Its widgets.\n' >changes/widgets.md
git add changes
echo "// changed" >>crates/core/src/lib.rs
gitc commit -qam "feat(core)!: a change that breaks clients"
scripts/release-prepare.sh "$next" >"$tmp/prepare.log"
check "the code's version goes up everywhere" bash -c "
  grep -q '^version = \"$next\"' Cargo.toml &&
  test \$(grep -A1 '^name = \"bragnan-' Cargo.lock | grep -c 'version = \"$next\"') -ge 20 &&
  grep -q '\"version\": \"$next\"' apps/web/package.json packages/sdk/package.json apps/extension/package.json &&
  grep -q 'version: \"$next\"' apps/mobile/app.config.ts &&
  sed -n 1,20p packages/sdk/openapi.json | grep -q '\"version\": \"$next\"'"
cargo_run() { if [ -n "$(host_cargo)" ]; then "$(host_cargo)" "$@"; else scripts/cargo-docker.sh "$@"; fi; }
lock_agrees() {
  cargo_run metadata --locked --offline --format-version 1 >/dev/null 2>&1 ||
    cargo_run metadata --locked --format-version 1 >/dev/null
}
check "the files of changes/ are gathered in the changelog, and gone" bash -c "
  test -z \"\$(find changes -name '*.md' ! -name README.md)\" &&
  awk '/^## $next /,0' CHANGELOG.md | head -n 8 | grep -A2 -x '### Pages' | xargs | grep -qx '### Pages - A page. - Its widgets.'"
check "the lock file agrees with the new version" lock_agrees
check "the app SDK keeps its own version" bash -c "! git diff --quiet HEAD -- Cargo.toml && git diff --quiet HEAD -- sdk"
gitc commit -qam "chore(release): v$next"
gitc tag -a "v$next" -m "v$next"
scripts/release-notes.sh "v$next" --repository "$repo" >"$tmp/notes.md"
check "the notes start with the changelog section" bash -c "head -n 1 '$tmp/notes.md' | grep -qx -- '- Something better.'"
check "the notes cover the commits since the previous release" grep -q "^## Changes since v$version\$" "$tmp/notes.md"
check "a breaking change is called out" bash -c "
  grep -A2 '^### Breaking changes' '$tmp/notes.md' | grep -q 'a change that breaks clients'"
check "the release files build for the new version" scripts/release-assets.sh "$next" --repository "$repo" --out "$tmp/next"

printf '\n\033[32mrelease tooling: all checks passed\033[0m\n'
