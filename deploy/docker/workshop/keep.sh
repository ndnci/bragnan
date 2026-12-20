#!/bin/sh
# What the sandbox controller does to the home of a workshop from outside (ADR-0090), in a container
# of its own without network: the commands of the workshop never see the snapshots. The home is at
# /home/workshop, the snapshots at /snapshots, one archive each, named by the controller.
set -u

used() { du -sk /home/workshop 2>/dev/null | cut -f1; }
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
  for f in /snapshots/*.tar.gz; do
    [ -f "$f" ] && echo "$(basename "$f" .tar.gz) $(stat -c %s "$f")"
  done
  exit 0
  ;;
# snapshot NAME KEEP: an archive of the home, then only the KEEP latest are kept.
snapshot)
  name=${2:?}
  keep=${3:?}
  if ! tar -C /home/workshop --exclude=./.cache -czf "/snapshots/.${name:?}" .; then
    rm -f "/snapshots/.${name:?}"
    exit 1
  fi
  mv "/snapshots/.$name" "/snapshots/$name.tar.gz" || exit 1
  find /snapshots -maxdepth 1 -name '*.tar.gz' | sort -r | tail -n "+$((keep + 1))" |
    while read -r old; do rm -f "/snapshots/$(basename "${old:?}")"; done
  ;;
# restore NAME: the home as it was. The archive is read whole before anything is deleted.
restore)
  archive="/snapshots/${2:?}.tar.gz"
  gzip -t "$archive" || exit 1
  find /home/workshop -mindepth 1 -delete || exit 1
  tar -C /home/workshop -xzf "$archive" || exit 1
  ;;
*) exit 64 ;;
esac
