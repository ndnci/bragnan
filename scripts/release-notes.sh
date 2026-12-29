#!/usr/bin/env bash
# Writes the notes of a release to standard output: the version's section of CHANGELOG.md, the
# Conventional Commits since the previous release grouped by kind, then how to install and how to
# check the files. BRAGNAN_INSTALL_URL (e.g. https://get.bragnan.com) leads the install section, with
# the release's own install.sh as the fallback; BRAGNAN_DOCS_URL adds a link to the documentation.
#
#   scripts/release-notes.sh v0.2.0 [previous tag] [--repository owner/name]
#
# The commits are taken up to the tag when it exists, up to HEAD otherwise.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"

tag="" previous="" repository="${GITHUB_REPOSITORY:-}" server="${GITHUB_SERVER_URL:-https://github.com}"
while [ $# -gt 0 ]; do
  case "$1" in
    --repository) repository="$2"; shift ;;
    -*) die "unknown option $1" ;;
    *) if [ -z "$tag" ]; then tag="$1"; else previous="$1"; fi ;;
  esac
  shift
done
[ -n "$tag" ] || die "usage: $0 vX.Y.Z [previous tag] [--repository owner/name]"
version="${tag#v}"
tag="v$version"
if [ -z "$repository" ]; then
  repository="$(git remote get-url origin 2>/dev/null | sed -E 's#^(git@[^:]+:|https?://[^/]+/)##; s#\.git$##')"
fi
owner="${repository%%/*}"
owner="${owner,,}"
end="HEAD"
git rev-parse -q --verify "refs/tags/$tag" >/dev/null && end="$tag"
if [ -z "$previous" ]; then
  previous="$(git describe --tags --abbrev=0 --match 'v[0-9]*' "$end^" 2>/dev/null || true)"
fi
range="$end"
[ -n "$previous" ] && range="$previous..$end"

# The version's section of the changelog, without its heading.
section="$(awk -v v="$version" '
  index($0, "## " v " ") == 1 || $0 == "## " v { p = 1; next }
  p && /^## / { exit }
  p' CHANGELOG.md | sed -e '/./,$!d')"
if [ -n "$section" ]; then
  printf '%s\n\n' "$section"
fi

# Commits by kind. A "!" after the type or a BREAKING CHANGE footer marks a breaking change.
declare -A groups=()
breaking=""
other=0
while IFS=$'\t' read -r sha subject; do
  [ -n "$sha" ] || continue
  if [[ "$subject" =~ ^([a-z]+)(\(([^\)]+)\))?(!)?:\ (.*)$ ]]; then
    type="${BASH_REMATCH[1]}" scope="${BASH_REMATCH[3]}" bang="${BASH_REMATCH[4]}" text="${BASH_REMATCH[5]}"
  else
    other=$((other + 1))
    continue
  fi
  line="- ${scope:+**$scope:** }$text ($sha)"
  if [ -n "$bang" ] || grep -q '^BREAKING[ -]CHANGE:' <<<"$(git log -1 --format=%B "$sha")"; then
    breaking+="$line"$'\n'
  fi
  case "$type" in
    feat | fix | perf | docs) groups[$type]+="$line"$'\n' ;;
    *) other=$((other + 1)) ;;
  esac
done < <(git log --reverse --no-merges --format='%h%x09%s' "$range")

{
  if [ -n "$previous" ]; then
    printf '## Changes since %s\n\n' "$previous"
  else
    printf '## Changes\n\n'
  fi
  if [ -n "$breaking" ]; then printf '### Breaking changes\n\n%s\n' "$breaking"; fi
  for kind in feat fix perf docs; do
    [ -n "${groups[$kind]:-}" ] || continue
    case "$kind" in
      feat) title="Features" ;;
      fix) title="Fixes" ;;
      perf) title="Performance" ;;
      docs) title="Documentation" ;;
    esac
    printf '<details><summary>%s</summary>\n\n%s\n</details>\n\n' "$title" "${groups[$kind]}"
  done
  if [ "$other" -gt 0 ]; then printf 'And %d maintenance commits.\n\n' "$other"; fi
} | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}'

direct="$server/$repository/releases/download/$tag/install.sh"
install_url="${BRAGNAN_INSTALL_URL:-$direct}"
docs_line=""
if [ -n "${BRAGNAN_DOCS_URL:-}" ]; then docs_line=$'\n'"Everything else is in the documentation: ${BRAGNAN_DOCS_URL%/}"$'\n'; fi
cat <<EOF

## Install

On a Linux server (the installer offers to install Docker when it is missing, asks for the
domain and creates the first administrator):

\`\`\`sh
curl -fsSL $install_url | sudo bash
\`\`\`
EOF
if [ "$install_url" != "$direct" ]; then
  host="${install_url#https://}"
  host="${host%%/*}"
  cat <<EOF

<details><summary>$host does not answer?</summary>

The same installer, straight from this release on GitHub:

\`\`\`sh
curl -fsSL $direct | sudo bash
\`\`\`
</details>
EOF
fi
cat <<EOF

To check the installer before running it:

\`\`\`sh
base=$server/$repository/releases/download/$tag
curl -fsSLO "\$base/install.sh" -fsSLO "\$base/SHA256SUMS"
sha256sum --check --ignore-missing SHA256SUMS
sudo bash install.sh install
\`\`\`

To try it in one container, on any machine with Docker:

\`\`\`sh
docker run -d --name bragnan -p 127.0.0.1:3000:3000 -v bragnan-data:/data ghcr.io/$owner/bragnan:$version
docker exec -it bragnan bragnan admin create --email you@example.org --name "Your name"
\`\`\`

An instance installed before updates with \`install.sh update --version $version\` from its
directory, which takes a backup first. Images: \`ghcr.io/$owner/bragnan:$version\` (all in one),
\`ghcr.io/$owner/bragnan-server:$version\` and \`ghcr.io/$owner/bragnan-web:$version\`
(linux/amd64 and linux/arm64), with the sandbox and voice images beside them.

On an Android phone: [bragnan-android.apk]($server/$repository/releases/download/$tag/bragnan-android.apk), added here a few
minutes after the rest ([how to install it]($server/$repository/blob/$tag/docs/operations/mobile.md#installing-the-app)).
$docs_line
## Check the files

Every file of this release but the Android app is listed in \`SHA256SUMS\`. That list is signed with Sigstore, and each
file has a build provenance attestation from the workflow that built it (the image signatures
need cosign 3 or newer):

\`\`\`sh
cosign verify-blob SHA256SUMS --bundle SHA256SUMS.sigstore.json \\
  --certificate-identity "$server/$repository/.github/workflows/release.yml@refs/tags/$tag" \\
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
gh attestation verify install.sh --repo $repository
gh attestation verify bragnan-android.apk --repo $repository
cosign verify ghcr.io/$owner/bragnan-server:$version \\
  --certificate-identity "$server/$repository/.github/workflows/images.yml@refs/tags/$tag" \\
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
\`\`\`
EOF
