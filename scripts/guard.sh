#!/usr/bin/env bash
# Runs a heavy command (a build, a test suite, an image) without taking the computer down.
#
#   scripts/guard.sh run [--name NAME] [--alongside] -- COMMAND [ARG...]
#   scripts/guard.sh room MIB      is there room for something that will use that much memory?
#   scripts/guard.sh jobs          how many jobs at once fit now (for a build Docker runs)
#   scripts/guard.sh status        what a command would get now, and what is running
#
# What it does, in this order:
#   1. One heavy command at a time on the computer, whatever the checkout or the terminal: the next
#      one waits for its turn. --alongside skips the queue, for servers that run for hours
#      (make dev); everything else still applies to them.
#   2. It starts only if there is room: a quarter of the memory (2 to 8 GiB) is left to the rest of
#      the computer. Otherwise it waits, then gives up.
#   3. The command gets at most half of the memory and half of the processors. It runs in a control
#      group of its own (a systemd scope), with no swap and a low priority. Beyond its memory, Linux
#      stops a process of that group, never the editor or the desktop. Without systemd (macOS, a
#      container), the limits are watched instead of enforced.
#   4. Compilers and test runners are told how many jobs fit (CARGO_BUILD_JOBS...).
#   5. While it runs, the computer is watched. If memory gets short all the same, the command is
#      stopped, with everything it started.
#
# Exit status: the command's own, or 75 when the guard refused to start it or stopped it.
#
# BRAGNAN_GUARD=0 turns it off, BRAGNAN_GUARD=1 turns it on where it is off by default: in GitHub
# Actions and in the dev VM, which are already bounded. BRAGNAN_GUARD_MEMORY_MB, BRAGNAN_GUARD_CPUS
# and BRAGNAN_GUARD_JOBS choose other limits; BRAGNAN_GUARD_WAIT is how long to wait for a turn or
# for room, in seconds (1800).
set -uo pipefail

GAVE_UP=75
PROC="${BRAGNAN_GUARD_PROC:-/proc}"       # the tests use a made-up one
SAMPLE="${BRAGNAN_GUARD_SAMPLE:-2}"       # seconds between two looks at the computer
BREACHES="${BRAGNAN_GUARD_BREACHES:-3}"   # bad looks in a row before stopping the command
LOCK="${BRAGNAN_GUARD_LOCK:-${XDG_RUNTIME_DIR:-/tmp}/bragnan-guard-$(id -u).lock}"
SMALLEST_MB=2048                          # under this, no build is worth starting

say() { printf 'guard: %s\n' "$*" >&2; }
fail() {
  say "$*"
  exit 2
}
gib() { awk -v mb="$1" 'BEGIN { printf "%.1f GiB", mb / 1024 }'; }
clamp() { # value lowest highest
  local v="$1"
  [ "$v" -ge "$2" ] || v="$2"
  [ "$v" -le "$3" ] || v="$3"
  echo "$v"
}
number() { [[ "$2" =~ ^[0-9]+$ ]] || fail "$1 must be a whole number, not \"$2\""; }

# ---- The computer --------------------------------------------------------------------------------

meminfo_mb() { awk -v key="$1:" '$1 == key { print int($2 / 1024); exit }' "$PROC/meminfo" 2>/dev/null; }

# The share of the last ten seconds, in percent, during which every task of the group waited for
# memory: the figure systemd-oomd watches.
stalled() { # pressure file
  awk '$1 == "full" { sub(/^avg10=/, "", $2); print int($2); found = 1; exit } END { if (!found) print 0 }' "$1" 2>/dev/null || echo 0
}

# The memory a group cannot give back, without the files it read or wrote: those only wait for the
# disk, and a slow disk is no reason to stop a command.
held_mb() { # folder of the group
  awk '$1 == "anon" || $1 == "shmem" { total += $2 } END { print int(total / 1048576) }' "$1/memory.stat" 2>/dev/null || echo 0
}

processors() { nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 2; }

measure() {
  TOTAL_MB="$(meminfo_mb MemTotal)"
  AVAILABLE_MB="$(meminfo_mb MemAvailable)"
  CORES="$(processors)"
  if [ -n "$TOTAL_MB" ] && [ -n "$AVAILABLE_MB" ]; then
    KEEP_MB="$(clamp $((TOTAL_MB / 4)) 2048 8192)"
    FLOOR_MB="$(clamp $((TOTAL_MB / 12)) 768 3072)"
    FREE_MB=$((AVAILABLE_MB - KEEP_MB))
    MEMORY_MB="$FREE_MB"
    [ "$MEMORY_MB" -le $((TOTAL_MB / 2)) ] || MEMORY_MB=$((TOTAL_MB / 2))
  else
    # No /proc/meminfo (macOS): the memory is neither measured nor limited.
    TOTAL_MB=0 AVAILABLE_MB=0 KEEP_MB=0 FLOOR_MB=0 FREE_MB=0 MEMORY_MB=0
  fi
  if [ "$TOTAL_MB" -gt 0 ] && [ -n "${BRAGNAN_GUARD_MEMORY_MB:-}" ]; then MEMORY_MB="$BRAGNAN_GUARD_MEMORY_MB"; fi
  CPUS="${BRAGNAN_GUARD_CPUS:-$(clamp $((CORES / 2)) 1 "$CORES")}"
  # About 2 GiB for a compiler at work on a large crate, or for a test worker.
  if [ -n "${BRAGNAN_GUARD_JOBS:-}" ]; then
    JOBS="$BRAGNAN_GUARD_JOBS"
  elif [ "$TOTAL_MB" -gt 0 ]; then
    JOBS="$(clamp $((MEMORY_MB / 2048)) 1 "$CPUS")"
  else
    JOBS="$CPUS"
  fi
}

room() { [ "$TOTAL_MB" = 0 ] || [ "$FREE_MB" -ge "${BRAGNAN_GUARD_MEMORY_MB:-$SMALLEST_MB}" ]; }

# The last processors of those this process may use: on many computers the first ones are the
# fastest, and they stay with the desktop.
last_processors() { # how many
  local list part from to all=()
  list="$(taskset -cp $$ 2>/dev/null | sed 's/.*: *//')"
  [ -n "$list" ] || return 0
  for part in ${list//,/ }; do
    from="${part%-*}" to="${part#*-}"
    while [ "$from" -le "$to" ]; do
      all+=("$from")
      from=$((from + 1))
    done
  done
  [ "${#all[@]}" -gt "$1" ] || return 0
  (
    IFS=,
    echo "${all[*]:$((${#all[@]} - $1))}"
  )
}

# Sets OOM_POLICY on the way: a process over the limit is stopped, and the others go on to say what
# happened. Before systemd 253, a scope has no such choice.
OOM_POLICY=()
can_scope() {
  [ "${BRAGNAN_GUARD_SCOPE:-1}" = 1 ] && command -v systemd-run >/dev/null 2>&1 || return 1
  OOM_POLICY=(-p OOMPolicy=continue)
  systemd-run --user --scope --quiet --collect -p MemoryMax=64M "${OOM_POLICY[@]}" true >/dev/null 2>&1 && return 0
  OOM_POLICY=()
  systemd-run --user --scope --quiet --collect -p MemoryMax=64M true >/dev/null 2>&1
}

# ---- The command and everything it started -------------------------------------------------------

descendants() { # pid
  ps -eo pid=,ppid= 2>/dev/null | awk -v root="$1" '
    { parent[$1] = $2 }
    END {
      for (pid in parent) {
        p = pid
        while (p in parent && p != root && p > 1) p = parent[p]
        if (p == root) print pid
      }
    }'
}

used_mb() { # pids...
  local list
  list="$(printf '%s,' "$@")"
  ps -o rss= -p "${list%,}" 2>/dev/null | awk '{ total += $1 } END { print int(total / 1024) }'
}

# Asks the command and everything it started to stop, then makes them.
stop_all() { # pid of the command, scope unit or ""
  if [ -n "$2" ]; then
    # TERM to the whole group, then KILL after the scope's TimeoutStopSec.
    systemctl --user stop "$2" >/dev/null 2>&1
    return 0
  fi
  local pids pid waited=0
  pids="$(descendants "$1")"
  # shellcheck disable=SC2086 # a list of process ids
  [ -z "$pids" ] || kill -TERM $pids 2>/dev/null
  while [ "$waited" -lt 50 ]; do
    local left=""
    for pid in $pids; do kill -0 "$pid" 2>/dev/null && left="$left $pid"; done
    [ -n "$left" ] || return 0
    sleep 0.2
    waited=$((waited + 1))
  done
  # shellcheck disable=SC2086
  kill -KILL $pids 2>/dev/null
  return 0
}

# Looks at the computer until the command ends; stops it, and writes why, when memory gets short.
watch() { # pid, scope unit or "", folder for notes
  local bad=0 why available group
  while sleep "$SAMPLE" >/dev/null 2>&1; do
    kill -0 "$1" 2>/dev/null || return 0
    why=""
    available="$(meminfo_mb MemAvailable)"
    group="$(cat "$3/group" 2>/dev/null || true)"
    if [ -n "$available" ] && [ "$available" -lt "$FLOOR_MB" ]; then
      why="the computer had only $(gib "$available") of memory left"
      # No time to look again when it is nearly all gone.
      [ "$available" -ge $((FLOOR_MB / 2)) ] || bad="$BREACHES"
    # This figure counts a command held at its own limit too: alone, it says nothing about the rest
    # of the computer.
    elif [ "${available:-0}" -lt "$KEEP_MB" ] && [ "$(stalled "$PROC/pressure/memory")" -ge 20 ]; then
      why="the whole computer was waiting for memory"
    elif [ -n "$group" ] && [ "$(stalled "$group/memory.pressure")" -ge 40 ] &&
      [ "$(held_mb "$group")" -ge $((MEMORY_MB * 3 / 4)) ]; then
      why="the command was stuck at its own memory limit ($(gib "$MEMORY_MB"))"
    elif [ -z "$2" ] && [ "$TOTAL_MB" -gt 0 ]; then
      local used
      # shellcheck disable=SC2046 # a list of process ids
      used="$(used_mb $(descendants "$1"))"
      [ "${used:-0}" -le "$MEMORY_MB" ] || why="the command used $(gib "$used"), over its limit of $(gib "$MEMORY_MB")"
    fi
    if [ -z "$why" ]; then
      bad=0
      continue
    fi
    bad=$((bad + 1))
    [ "$bad" -ge "$BREACHES" ] || continue
    echo "$why" >"$3/stopped"
    stop_all "$1" "$2"
    return 0
  done
}

# Runs inside the scope: notes the control group for the watch, and what Linux had to stop in it.
inside() { # folder for notes, command...
  local notes="$1" group status killed
  shift
  group="/sys/fs/cgroup$(sed -n 's/^0:://p' /proc/self/cgroup)"
  echo "$group" >"$notes/group"
  "$@"
  status=$?
  killed="$(awk '$1 == "oom_kill" { print $2 }' "$group/memory.events" 2>/dev/null)"
  [ "${killed:-0}" -eq 0 ] || echo "$killed" >"$notes/killed"
  exit "$status"
}

# ---- Commands ------------------------------------------------------------------------------------

take_turn() { # name, deadline
  command -v flock >/dev/null 2>&1 || return 0
  # Opened without truncating: the file names the command that holds the lock.
  exec 9>>"$LOCK" || fail "cannot open $LOCK"
  if ! flock -n 9; then
    say "waiting for another heavy command to end: $(head -n 1 "$LOCK" 2>/dev/null)"
    if ! flock -w "$(($2 > SECONDS ? $2 - SECONDS : 0))" 9; then
      say "still running; $1 was not started (make guard-status shows what runs)"
      exit "$GAVE_UP"
    fi
  fi
  printf '%s, process %s, in %s\n' "$1" "$$" "$PWD" >"$LOCK"
}

wait_for_room() { # name, deadline
  local told=0
  measure
  until room; do
    if [ "$SECONDS" -ge "$2" ]; then
      say "not enough free memory for $1: $(gib "$AVAILABLE_MB") available, $(gib "$KEEP_MB") of it kept for the rest of the computer. Close something, then try again."
      exit "$GAVE_UP"
    fi
    [ "$told" = 1 ] || say "waiting for memory: $(gib "$AVAILABLE_MB") available, $(gib "$KEEP_MB") of it kept for the rest of the computer"
    told=1
    sleep "$(clamp $(($2 - SECONDS)) 0 5)"
    measure
  done
}

run() {
  local name="" alongside=0
  while [ $# -gt 0 ]; do
    case "$1" in
      --name)
        [ $# -ge 2 ] || fail "--name needs a value"
        name="$2"
        shift 2
        ;;
      --alongside)
        alongside=1
        shift
        ;;
      --)
        shift
        break
        ;;
      *) fail "unknown option $1 (usage: scripts/guard.sh run [--name NAME] [--alongside] -- COMMAND)" ;;
    esac
  done
  [ $# -gt 0 ] || fail "no command given"

  local on=1
  # Both are bounded by whoever started them: a runner, a virtual machine.
  if [ -n "${GITHUB_ACTIONS:-}" ] || [ -f /etc/bragnan/dev-vm ]; then on=0; fi
  # Already inside: the first guard counts for everything below it.
  if [ "${BRAGNAN_GUARD:-$on}" = 0 ] || [ -n "${BRAGNAN_GUARD_ACTIVE:-}" ]; then
    export BRAGNAN_GUARD_ACTIVE=1
    exec "$@"
  fi

  local setting
  for setting in BRAGNAN_GUARD_MEMORY_MB BRAGNAN_GUARD_CPUS BRAGNAN_GUARD_JOBS BRAGNAN_GUARD_WAIT; do
    [ -z "${!setting:-}" ] || number "$setting" "${!setting}"
  done
  if [ -z "$name" ]; then
    # The program and its subcommand, never all its arguments: they may hold a password.
    name="$(basename "$1")"
    case "${2:-}" in "" | -* | */* | *=* | *" "*) ;; *) name="$name $2" ;; esac
  fi

  local deadline=$((SECONDS + ${BRAGNAN_GUARD_WAIT:-1800}))
  [ "$alongside" = 1 ] || take_turn "$name" "$deadline"
  wait_for_room "$name" "$deadline"

  local unit="" limits="$CPUS of $CORES processors, jobs at once: $JOBS" prefix=() cpus
  [ "$TOTAL_MB" = 0 ] || limits="up to $(gib "$MEMORY_MB") of memory, $limits"
  if [ "$TOTAL_MB" -gt 0 ] && can_scope; then unit="bragnan-guard-$$.scope"; fi
  if command -v taskset >/dev/null 2>&1; then
    cpus="$(last_processors "$CPUS")"
    [ -z "$cpus" ] || prefix+=(taskset -c "$cpus")
  fi
  prefix+=(nice -n 10)
  say "$name: $limits"

  NOTES="$(mktemp -d)" || fail "cannot create a temporary folder"
  trap 'rm -rf "$NOTES"' EXIT
  export BRAGNAN_GUARD_ACTIVE=1 BRAGNAN_GUARD_MEMORY_MB="$MEMORY_MB" BRAGNAN_GUARD_CPUS="$CPUS" BRAGNAN_GUARD_JOBS="$JOBS"
  export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-$JOBS}" VITEST_MAX_WORKERS="${VITEST_MAX_WORKERS:-$JOBS}"
  # pnpm -r: one package after the other, each already uses several processors.
  export npm_config_workspace_concurrency="${npm_config_workspace_concurrency:-1}"

  # The command keeps this terminal, and does not inherit the lock: something it leaves behind must
  # not hold everybody else back.
  if [ -n "$unit" ]; then
    systemd-run --user --scope --quiet --collect --unit "$unit" \
      -p MemoryMax="${MEMORY_MB}M" -p MemorySwapMax=0 -p CPUWeight=20 -p TimeoutStopSec=15 "${OOM_POLICY[@]}" \
      -- "${prefix[@]}" "$SELF" inside "$NOTES" "$@" <&0 9>&- &
  else
    "${prefix[@]}" "$@" <&0 9>&- &
  fi
  local child=$! watcher status
  watch "$child" "$unit" "$NOTES" </dev/null 9>&- &
  watcher=$!

  # Ctrl-C reaches the command by itself: it is in the same terminal. Anything else is passed on.
  trap : INT
  trap 'stop_all "$child" "$unit"' TERM HUP
  while :; do
    wait "$child"
    status=$?
    kill -0 "$child" 2>/dev/null || break
  done
  if [ -s "$NOTES/stopped" ]; then
    wait "$watcher" 2>/dev/null
    say "stopped $name: $(cat "$NOTES/stopped"). Nothing is wrong with the command itself: free some memory, or run less at once, then try again."
    exit "$GAVE_UP"
  fi
  kill "$watcher" 2>/dev/null
  # Whatever the command left running ends with it.
  if [ -n "$unit" ] && systemctl --user is-active --quiet "$unit" 2>/dev/null; then stop_all "$child" "$unit"; fi
  # 137 without a note: Linux stopped the whole group, the process that takes the notes included.
  if [ "$status" -ne 0 ] && { [ -s "$NOTES/killed" ] || { [ -n "$unit" ] && [ "$status" = 137 ]; }; }; then
    say "$name went over its $(gib "$MEMORY_MB"), so Linux stopped $(cat "$NOTES/killed" 2>/dev/null || echo all) of its processes: that is why it failed. Give it fewer jobs (BRAGNAN_GUARD_JOBS=2) or run a smaller part."
  fi
  exit "$status"
}

room_for() {
  number "The memory needed" "${1:-}"
  measure
  [ "$TOTAL_MB" = 0 ] && return 0
  [ $((AVAILABLE_MB - $1)) -ge "$KEEP_MB" ] && return 0
  say "this needs $(gib "$1") of memory: $(gib "$AVAILABLE_MB") is available, and $(gib "$KEEP_MB") of it stays with the rest of the computer"
  return "$GAVE_UP"
}

status() {
  measure
  if [ "$TOTAL_MB" = 0 ]; then
    echo "The memory of this computer cannot be read here: commands get $CPUS of $CORES processors and a low priority."
    return 0
  fi
  echo "Computer:  $(gib "$TOTAL_MB") of memory, $(gib "$AVAILABLE_MB") available, $CORES processors"
  echo "Kept free: $(gib "$KEEP_MB") when a command starts; under $(gib "$FLOOR_MB"), the command is stopped"
  if room; then echo "A command: up to $(gib "$MEMORY_MB"), $CPUS processors, jobs at once: $JOBS"; else echo "A command: would wait for memory"; fi
  if can_scope; then echo "Limits:    enforced by Linux (a control group per command)"; else echo "Limits:    watched every ${SAMPLE} s (no systemd user session here)"; fi
  if command -v flock >/dev/null 2>&1 && [ -s "$LOCK" ] && ! flock -n "$LOCK" true; then
    echo "Running:   $(head -n 1 "$LOCK")"
  else
    echo "Running:   nothing"
  fi
}

SELF="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
case "${1:-}" in
  run)
    shift
    run "$@"
    ;;
  inside)
    shift
    inside "$@"
    ;;
  room) room_for "${2:-}" ;;
  jobs)
    # Nothing where the guard is off: the tools then choose by themselves.
    if [ -z "${GITHUB_ACTIONS:-}" ] && [ ! -f /etc/bragnan/dev-vm ] && [ "${BRAGNAN_GUARD:-1}" != 0 ]; then
      measure
      echo "$JOBS"
    fi
    ;;
  status) status ;;
  *)
    sed -n '2,/^set -/p' "$SELF" | sed '$d; s/^# \{0,1\}//'
    [ "${1:-}" = help ] || [ "${1:-}" = --help ] || exit 2
    ;;
esac
