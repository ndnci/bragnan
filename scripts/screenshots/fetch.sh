#!/bin/sh
# Copy the current screenshots from the `screenshots` branch into the documentation site
# (docs/public/screenshots, ignored by Git). Used by docs.yml and before `pnpm --filter @bragnan/docs dev`.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
target="$root/docs/public/screenshots"
if ! git -C "$root" fetch -q --depth 1 origin screenshots; then
  echo "No screenshots branch yet." >&2
  exit 0
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
git -C "$root" archive FETCH_HEAD current | tar -x -C "$tmp"
mkdir -p "$target"
# The `screen-*` captures are for pull request previews only: the site does not use them.
find "$tmp/current" -maxdepth 1 -name '*.png' ! -name 'screen-*' -exec cp {} "$target"/ \;
echo "Screenshots copied to $target"
