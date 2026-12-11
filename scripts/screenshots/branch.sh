#!/bin/sh
# Read and write the `screenshots` branch, kept as a single commit so that it never grows.
#
#   branch.sh clone DIR          check the branch out into DIR (an empty one if it is missing)
#   branch.sh store DIR MESSAGE  replace the branch with one commit of DIR, if anything changed
#
# Needs GH_TOKEN and GITHUB_REPOSITORY (GitHub Actions). Writes are serialised by the calling
# workflow's concurrency group; --force-with-lease still refuses to overwrite an unexpected head.
set -eu
remote="https://x-access-token:${GH_TOKEN}@github.com/${GITHUB_REPOSITORY}.git"
command=$1
dir=$2
case "$command" in
clone)
  if git clone -q --depth 1 --branch screenshots "$remote" "$dir" 2>/dev/null; then
    git -C "$dir" rev-parse HEAD > "$dir/.git/lease"
  else
    git init -q -b screenshots "$dir"
    : > "$dir/.git/lease"
  fi
  ;;
store)
  message=$3
  cd "$dir"
  git add -A
  lease=$(cat .git/lease)
  if [ -n "$lease" ] && git diff --cached --quiet "$lease"; then
    echo "The screenshots branch did not change."
    exit 0
  fi
  tree=$(git write-tree)
  commit=$(git -c user.name="github-actions[bot]" -c user.email="41898282+github-actions[bot]@users.noreply.github.com" \
    commit-tree "$tree" -m "$message")
  git push -q --force-with-lease="screenshots:$lease" "$remote" "$commit:refs/heads/screenshots"
  echo "Stored $commit on the screenshots branch."
  ;;
*)
  echo "usage: branch.sh clone DIR | store DIR MESSAGE" >&2
  exit 2
  ;;
esac
