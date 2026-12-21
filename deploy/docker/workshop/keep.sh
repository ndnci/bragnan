#!/bin/bash
# What the sandbox controller does to the home of a workshop from outside (ADR-0090), in a container
# of its own without network: the commands of the workshop never see the snapshots. The home is at
# /home/workshop, the snapshots at /snapshots, one archive each, named by the controller.
# It also lists and deletes the instance's kits, at /opt/kits (ADR-0100).
set -u

# A folder closed to its own owner would hide what it holds: opened again, then measured.
reachable() { find /home/workshop -type d ! -perm -700 -exec chmod u+rwx {} \; 2>/dev/null; }
used() {
  local size
  if ! size=$(du -sk /home/workshop 2>/dev/null); then
    reachable
    size=$(du -sk /home/workshop 2>/dev/null)
  fi
  echo "${size%%[!0-9]*}"
}
free() { df -Pk /home/workshop | awk 'NR==2{print $4}'; }

case "${1:-}" in
# Every few seconds, for as long as the workshop runs: kilobytes used, kilobytes free on the disk.
watch)
  while :; do
    echo "$(used) $(free)"
    sleep 2
  done
  ;;
# Kilobytes used, kilobytes free, then each snapshot with its size in bytes.
measure)
  echo "$(used) $(free)"
  for f in /snapshots/*.tar.zst; do
    [ -f "$f" ] && echo "$(basename "$f" .tar.zst) $(stat -c %s "$f")"
  done
  exit 0
  ;;
# snapshot NAME KEEP: an archive of the home, then only the KEEP latest are kept.
snapshot)
  name=${2:?}
  keep=${3:?}
  # One that was cut short.
  find /snapshots -maxdepth 1 -name '.*' -type f -delete
  reachable
  if ! tar -C /home/workshop --exclude=./.cache -I "zstd -q -1 -T0" -cf "/snapshots/.${name:?}" .; then
    rm -f "/snapshots/.${name:?}"
    exit 1
  fi
  mv "/snapshots/.$name" "/snapshots/$name.tar.zst" || exit 1
  find /snapshots -maxdepth 1 -name '*.tar.zst' | sort -r | tail -n "+$((keep + 1))" |
    while read -r old; do rm -f "/snapshots/$(basename "${old:?}")"; done
  ;;
# trim LIMIT SINCE: what was written since that time (seconds), the largest files first, is deleted
# until the home holds LIMIT kilobytes. For a home that took the space the server itself needs: a
# disk with a quota would have refused these writes.
trim)
  limit=${2:?}
  since=${3:?}
  left=$(used)
  while [ "$left" -gt "$limit" ] && IFS= read -r -d '' line; do
    rm -f -- "${line#* }" && left=$((left - ${line%% *}))
  done < <(find /home/workshop -type f -newerct "@$since" -printf '%k %p\0' | sort -z -rn)
  ;;
# restore NAME: the home as it was. The archive is read whole before anything is deleted.
restore)
  archive="/snapshots/${2:?}.tar.zst"
  zstd -q -t "$archive" || exit 1
  reachable
  find /home/workshop -mindepth 1 -delete || exit 1
  tar -C /home/workshop -I zstd -xf "$archive" || exit 1
  ;;
# kits: kilobytes free on the disk, then each kit's folder (ADR-0100): its name, 1 when its
# installation ended, its kilobytes.
kits)
  df -Pk /opt/kits | awk 'NR==2{print $4}'
  for dir in /opt/kits/*/; do
    [ -d "$dir" ] || continue
    ready=0
    [ -f "${dir}kit.json" ] && ready=1
    size=$(du -sk "$dir" 2>/dev/null)
    echo "$(basename "$dir") $ready ${size%%[!0-9]*}"
  done
  exit 0
  ;;
# kits-remove FOLDER: deletes a kit. The controller checked its name.
kits-remove)
  folder=${2:?}
  case "$folder" in */* | .* | "") exit 64 ;; esac
  rm -rf -- "/opt/kits/${folder:?}"
  ;;
*) exit 64 ;;
esac
