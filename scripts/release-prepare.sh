#!/usr/bin/env bash
# Prepares a release in the working tree, and only there: it sets the new version everywhere the
# product carries it, gathers the files of changes/ into the changelog's "Unreleased" section
# (release-pictures.py, ADR-0279) and turns that section into the version's.
# It commits, tags and pushes nothing: it prints the commands to review and run.
#
#   scripts/release-prepare.sh 0.2.0            (or: make release-prepare VERSION=0.2.0)
#
# The app SDK (sdk/rust) and the app build template have versions of their own and are left alone.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"

new="${1:-}"
new="${new#v}"
SEMVER='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z.-]+)?$'
[[ "$new" =~ $SEMVER ]] || die "usage: $0 X.Y.Z[-pre] (semantic version, without or with a leading v)"

current="$(awk -F'"' '/^\[workspace.package\]/ { p = 1 } p && /^version = / { print $2; exit }' Cargo.toml)"
[ -n "$current" ] || die "no workspace version in Cargo.toml"
git rev-parse -q --verify "refs/tags/v$new" >/dev/null && die "tag v$new already exists"
# The first release keeps the version the code already has; later ones must go up
# (a pre-release sorts before its release).
if [ "$new" != "$current" ]; then
  newer="$(printf '%s\n%s\n' "$current" "$new" | sed '/-/!s/$/_/' | sort -V | tail -n 1 | sed 's/_$//')"
  [ "$newer" = "$new" ] || die "$new is not newer than $current"
elif git rev-parse -q --verify "refs/tags/v$current" >/dev/null; then
  die "v$current is released already: choose the next version"
fi
[ -z "$(git status --porcelain --untracked-files=no)" ] || die "the working tree has changes: commit or stash them first"
grep -q '^## Unreleased' CHANGELOG.md || die "CHANGELOG.md has no '## Unreleased' section to release"
python3 -I scripts/release-pictures.py gather CHANGELOG.md changes
notes="$(awk '/^## Unreleased/ { p = 1; next } p && /^## / { exit } p' CHANGELOG.md |
  grep -v -e '^[[:space:]]*$' -e '^Nothing yet\.$' -e 'not yet released\.$' || true)"
[ -n "$notes" ] || die "changes/ has no file and the Unreleased section of CHANGELOG.md is empty: describe the changes first"

if [ "$new" != "$current" ]; then
  # Cargo: the workspace version, then the lock file entries of the workspace's own crates.
  sed -i "/^\[workspace.package\]/,/^\[/ s/^version = \"$current\"/version = \"$new\"/" Cargo.toml
  # Offline when the dependencies are already downloaded, as on a development machine.
  cargo_run() { if [ -n "$(host_cargo)" ]; then "$(host_cargo)" "$@"; else scripts/cargo-docker.sh "$@"; fi; }
  cargo_run update --workspace --offline -q 2>/dev/null || cargo_run update --workspace -q
  # The desktop app is a workspace of its own, and has some of ours in its lock file. Only their version
  # is written there: `cargo update` also chose other dependencies, which a release must not do.
  desktop=apps/desktop/src-tauri/Cargo.toml
  sed -i "0,/^version = \"$current\"/ s//version = \"$new\"/" "$desktop"
  sed -i "/^name = \"bragnan-/ { n; s/^version = \"$current\"\$/version = \"$new\"/ }" "${desktop%.toml}.lock"

  # JavaScript packages of the product, and the phone app's own version.
  for f in apps/web/package.json apps/mobile/package.json apps/extension/package.json apps/desktop/package.json \
    packages/sdk/package.json packages/client/package.json packages/presence/package.json packages/wake/package.json packages/maps/package.json packages/i18n/package.json packages/reference/package.json \
    services/voice/package.json services/browser/package.json; do
    sed -i "0,/\"version\": \"$current\"/ s//\"version\": \"$new\"/" "$f"
  done
  sed -i "0,/version: \"$current\"/ s//version: \"$new\"/" apps/mobile/app.config.ts
  # The OpenAPI document carries the API's version in its info block.
  sed -i "1,20 s/\"version\": \"$current\"/\"version\": \"$new\"/" packages/sdk/openapi.json
fi

# Changelog: the version's section, and an empty Unreleased section above it. Placeholder lines
# of the Unreleased section ("Nothing yet.", "… not yet released.") do not go into the release.
today="$(date -u +%Y-%m-%d)"
awk -v v="$new" -v d="$today" '
  function placeholder(l) { return l == "Nothing yet." || l ~ /not yet released\.$/ }
  !done && /^## Unreleased/ { print "## Unreleased\n\nNothing yet.\n\n## " v " — " d; done = 1; inrel = 1; next }
  inrel && /^## / { inrel = 0 }
  inrel && placeholder($0) { skip = 1; next }
  inrel && skip && $0 == "" { skip = 0; next }
  { skip = 0; print }
' CHANGELOG.md >CHANGELOG.md.new && mv CHANGELOG.md.new CHANGELOG.md

c_ok "version $current → $new"
git status --short
cat <<EOF

Review the changes (git diff), check that CHANGELOG.md reads well for $new, then:

  make release-check
  git commit -am "chore(release): v$new"
  git tag -a v$new -m "Bragnan $new"
  git push origin main v$new

The tag starts the workflows, and nothing else is needed: the signed release files and the
published release with its notes, the images, the documentation and fresh screenshots. They wait
for the full run of CI on the tagged commit, and publish nothing if it did not pass.
EOF
