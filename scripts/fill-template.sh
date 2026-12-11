#!/usr/bin/env bash
# Fills the release placeholders of a deployment file: @VERSION@, @RELEASE_BASE@, @IMAGE_PREFIX@,
# @REPOSITORY_URL@, @DOCS_URL@ and @INSTALL_URL@. Used by scripts/release-assets.sh for the files attached to a release and
# by the documentation, which shows the same files as they were released.
#
#   scripts/fill-template.sh --version 0.2.0 --repository-url https://github.com/owner/bragnan SRC [DEST]
#
# --docs-url and --install-url (default: $BRAGNAN_DOCS_URL and $BRAGNAN_INSTALL_URL) give the
# project's own addresses, e.g. https://docs.bragnan.com and https://get.bragnan.com. Without them,
# the repository's GitHub Pages site and its latest release's install.sh.
#
# SRC - reads standard input. Without DEST the result goes to standard output. Images are ghcr.io/<owner, lowercase>.
# Refuses to leave a placeholder behind.
set -euo pipefail

die() { printf 'fill-template: %s\n' "$*" >&2; exit 1; }

version="" repository_url="" src="" dest=""
docs_url="${BRAGNAN_DOCS_URL:-}" install_url="${BRAGNAN_INSTALL_URL:-}"
while [ $# -gt 0 ]; do
  case "$1" in
    --version) version="${2:-}"; shift ;;
    --repository-url) repository_url="${2:-}"; shift ;;
    --docs-url) docs_url="${2:-}"; shift ;;
    --install-url) install_url="${2:-}"; shift ;;
    -?*) die "unknown option $1" ;;
    *) if [ -z "$src" ]; then src="$1"; elif [ -z "$dest" ]; then dest="$1"; else die "too many arguments"; fi ;;
  esac
  shift
done
[ -n "$version" ] && [ -n "$repository_url" ] && [ -n "$src" ] ||
  die "usage: fill-template.sh --version X.Y.Z --repository-url URL SRC [DEST]"
[ "$src" = - ] || [ -f "$src" ] || die "no file $src" # - reads standard input
repository_url="${repository_url%/}"
[[ "$repository_url" =~ ^https?://[^/]+/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+)$ ]] ||
  die "the repository URL must look like https://github.com/owner/name"
owner="${BASH_REMATCH[1]}"
owner="${owner,,}"
name="${BASH_REMATCH[2]}"
docs_url="${docs_url%/}"
docs_url="${docs_url:-https://$owner.github.io/$name}"
install_url="${install_url:-$repository_url/releases/latest/download/install.sh}"
https_url='^https://[^[:space:]#&\]+$' # no character that sed would read in the replacement
for u in "$docs_url" "$install_url"; do
  [[ "$u" =~ $https_url ]] || die "not an https address: $u"
done

out="$(sed -e "s#@VERSION@#$version#g" -e "s#@RELEASE_BASE@#$repository_url/releases/download#g" \
  -e "s#@IMAGE_PREFIX@#ghcr.io/$owner#g" -e "s#@REPOSITORY_URL@#$repository_url#g" \
  -e "s#@DOCS_URL@#$docs_url#g" -e "s#@INSTALL_URL@#$install_url#g" "$src"; printf x)"
out="${out%x}"
if grep -qE '@(VERSION|RELEASE_BASE|IMAGE_PREFIX|REPOSITORY_URL|DOCS_URL|INSTALL_URL)@' <<<"$out"; then die "placeholder left in $src"; fi
if [ -n "$dest" ]; then printf '%s' "$out" >"$dest"; else printf '%s' "$out"; fi
