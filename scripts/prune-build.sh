#!/usr/bin/env bash
# Prunes old Rust build artifacts inside ./target only. Dry-run by default.
#   APPLY=1           actually delete
#   MAX_AGE_DAYS=14   age threshold (files not modified for this many days)
# Never runs while a cargo build is active, never touches anything outside ./target.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
target="$BRAGNAN_ROOT/target"
age="${MAX_AGE_DAYS:-14}"
[[ "$age" =~ ^[0-9]+$ ]] || die "MAX_AGE_DAYS must be an integer"
[ -d "$target" ] || { echo "no target/ directory"; exit 0; }
if pgrep -x cargo >/dev/null 2>&1 || pgrep -f 'rust:.*cargo' >/dev/null 2>&1 || [ -n "$(find "$target" -name '.cargo-lock' -mmin -5 2>/dev/null)" ]; then
  die "a cargo build appears to be running; retry later"
fi
before=$(du -sk "$target" | cut -f1)
mapfile -t victims < <(find "$target" -mindepth 3 -maxdepth 4 \( -path '*/incremental/*' -o -path '*/deps/*' -o -path '*/build/*' \) -mtime +"$age" -print 2>/dev/null)
size=0
for v in "${victims[@]}"; do s=$(du -sk "$v" 2>/dev/null | cut -f1); size=$((size + ${s:-0})); done
echo "target/: $((before / 1024)) MiB; ${#victims[@]} entries older than ${age} days (~$((size / 1024)) MiB)"
if [ "${APPLY:-0}" != "1" ]; then
  echo "dry-run: nothing deleted (run with APPLY=1 to delete)"
  exit 0
fi
for v in "${victims[@]}"; do
  case "$v" in "$target"/*) rm -rf -- "$v";; *) die "refusing to delete outside target/: $v";; esac
done
echo "deleted; target/ is now $(( $(du -sk "$target" | cut -f1) / 1024 )) MiB"
