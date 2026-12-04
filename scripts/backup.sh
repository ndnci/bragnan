#!/usr/bin/env bash
# Creates a backup archive in ./backups: PostgreSQL dump (custom format) + local object storage.
# Encryption: set BACKUP_AGE_RECIPIENT (age public key) to encrypt; the vault master key is only
# included in encrypted backups. Plaintext backups exclude it and print a warning.
# Retention: BACKUP_KEEP (default 7) most recent archives are kept; older ones are listed, not deleted,
# unless BACKUP_PRUNE=1.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"
load_env
ts="$(date -u +%Y%m%dT%H%M%SZ)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p backups
chmod 700 backups

echo "Dumping database"
compose_dev exec -T postgres pg_dump -U postgres -d bragnan -Fc --no-owner > "$work/database.dump"
[ -s "$work/database.dump" ] || die "empty database dump"
storage="${BRAGNAN_STORAGE_DIR:-./data/objects}"
if [ -d "$storage" ]; then
  echo "Archiving object storage ($storage)"
  tar -C "$(dirname "$storage")" -cf "$work/objects.tar" "$(basename "$storage")"
fi
cat > "$work/manifest.json" <<JSON
{"format":1,"created_at":"$ts","includes_master_key":$([ -n "${BACKUP_AGE_RECIPIENT:-}" ] && echo true || echo false)}
JSON
if [ -n "${BACKUP_AGE_RECIPIENT:-}" ]; then
  have age || die "BACKUP_AGE_RECIPIENT is set but 'age' is not installed"
  cp "${BRAGNAN_MASTER_KEY_FILE:-./data/secrets/master.key}" "$work/master.key"
  out="backups/bragnan-$ts.tar.age"
  tar -C "$work" -cf - . | age -r "$BACKUP_AGE_RECIPIENT" > "$out"
else
  out="backups/bragnan-$ts.tar"
  tar -C "$work" -cf "$out" .
  c_warn "backup is NOT encrypted and does not contain the vault master key; back up the key separately"
fi
chmod 600 "$out"
(cd backups && sha256sum "$(basename "$out")" > "$(basename "$out").sha256")
c_ok "backup written: $out"

keep="${BACKUP_KEEP:-7}"
mapfile -t old < <(ls -1t backups/bragnan-*.tar* 2>/dev/null | grep -v '\.sha256$' | tail -n +$((keep + 1)))
if [ "${#old[@]}" -gt 0 ]; then
  if [ "${BACKUP_PRUNE:-0}" = "1" ]; then rm -f -- "${old[@]}" "${old[@]/%/.sha256}"; c_ok "pruned ${#old[@]} old backup(s)";
  else c_warn "${#old[@]} backup(s) beyond retention ($keep); run with BACKUP_PRUNE=1 to delete them"; fi
fi
