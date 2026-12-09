#!/usr/bin/env bash
# Fails when a path quoted in the requirements matrix does not exist, so the matrix cannot point
# at code, tests or docs that moved or were never written.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"
matrix=docs/architecture/requirements-matrix.md
missing=0
# Quoted paths: `something/with/a/slash` or a top-level file with an extension.
while IFS= read -r path; do
  if [ ! -e "$path" ]; then
    echo "requirements matrix: $path does not exist" >&2
    missing=1
  fi
done < <(grep -o '`[^` ]*`' "$matrix" | tr -d '`' | grep -E '/|\.[a-z]+$' | sort -u)
# Every ADR the matrix cites exists.
while IFS= read -r adr; do
  ls docs/architecture/adr/"${adr#ADR-}"-*.md >/dev/null 2>&1 || { echo "requirements matrix: $adr does not exist" >&2; missing=1; }
done < <(grep -oE 'ADR-[0-9]{4}' "$matrix" | sort -u)
[ "$missing" = 0 ] || exit 1
c_ok "requirements matrix: every referenced path exists"
