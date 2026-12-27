#!/bin/sh
# The migrations of the database, compared with those of the last published version.
#
#   scripts/check-migrations.sh [<tag>]      the last v* tag before this commit, unless another is named
#
# An instance runs the ones it lacks from the smallest number to the largest, and refuses to start when one it ran
# has changed. So:
#   - a published migration is never changed, renamed or removed;
#   - a new one has a number after all the published ones. With an earlier number it runs last on an instance that is
#     updated and in the middle on a new one: whatever both write, a function for example, then differs between them.
set -eu
cd "$(git rev-parse --show-toplevel)"
folder=crates/db/migrations

tag="${1:-$(git describe --tags --abbrev=0 --match 'v[0-9]*' 2>/dev/null || true)}"
if [ -z "$tag" ]; then
  echo "error: no version tag here: fetch them with git fetch --tags" >&2
  exit 1
fi
last=$(git ls-tree --name-only "$tag" "$folder/" | sort | tail -n 1)
if [ -z "$last" ]; then
  echo "error: $tag has no migration in $folder" >&2
  exit 1
fi

wrong=0
changed=$(git diff --no-renames --name-only --diff-filter=a "$tag" -- "$folder")
for file in $changed; do
  echo "error: $file is in $tag: instances that ran it would not start any more. Write what is new in another migration." >&2
  wrong=1
done
number() { basename "$1" | cut -d_ -f1; }
added=$(
  git diff --no-renames --name-only --diff-filter=A "$tag" -- "$folder"
  git ls-files --others --exclude-standard -- "$folder"
)
for file in $added; do
  if [ "$(number "$file")" -le "$(number "$last")" ]; then
    echo "error: $file comes before $(basename "$last"), which is in $tag: give it a number after that one." >&2
    wrong=1
  fi
done
[ "$wrong" = 0 ] || exit 1
echo "The migrations follow those of $tag ($(echo "$added" | grep -c . || true) new)."
