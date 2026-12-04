#!/usr/bin/env bash
# Restores a backup created by scripts/backup.sh into the dev/self-hosted stack.
# Destructive for the current database content: requires typing the word "restore".
# Existing object storage is moved aside (never deleted).
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"
load_env
file="${1:-}"
[ -n "$file" ] && [ -f "$file" ] || die "usage: make restore FILE=backups/bragnan-<ts>.tar[.age]"
if [ -f "$file.sha256" ]; then (cd "$(dirname "$file")" && sha256sum -c "$(basename "$file").sha256") || die "checksum mismatch"; fi
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
case "$file" in
  *.age) have age || die "'age' is required to decrypt"; [ -n "${BACKUP_AGE_IDENTITY:-}" ] || die "set BACKUP_AGE_IDENTITY to your age identity file"
         age -d -i "$BACKUP_AGE_IDENTITY" "$file" | tar -C "$work" -xf - ;;
  *) tar -C "$work" -xf "$file" ;;
esac
[ -s "$work/database.dump" ] || die "archive has no database.dump"
echo "This will REPLACE the content of database 'bragnan' with the backup from $(grep -o '"created_at":"[^"]*"' "$work/manifest.json" | cut -d'"' -f4)."
read -r -p "Type 'restore' to continue: " answer
[ "$answer" = "restore" ] || die "aborted"
compose_dev exec -T postgres pg_restore -U postgres -d bragnan --clean --if-exists --no-owner --role=bragnan_owner < "$work/database.dump"
c_ok "database restored"
if [ -f "$work/objects.tar" ]; then
  storage="${BRAGNAN_STORAGE_DIR:-./data/objects}"
  if [ -d "$storage" ]; then mv "$storage" "$storage.before-restore-$(date -u +%Y%m%dT%H%M%SZ)"; c_warn "previous objects moved aside (not deleted)"; fi
  tar -C "$(dirname "$storage")" -xf "$work/objects.tar"
  c_ok "object storage restored"
fi
if [ -f "$work/master.key" ]; then
  key="${BRAGNAN_MASTER_KEY_FILE:-./data/secrets/master.key}"
  if [ -f "$key" ] && ! cmp -s "$key" "$work/master.key"; then
    cp "$key" "$key.before-restore"; c_warn "existing master key saved as $key.before-restore"
  fi
  install -m 600 "$work/master.key" "$key"
  c_ok "vault master key restored"
fi
echo "Restart the API and worker to pick up the restored data."
