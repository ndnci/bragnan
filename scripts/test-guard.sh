#!/usr/bin/env bash
# Tests of scripts/guard.sh, on commands that weigh nothing: a made-up /proc says how much memory
# the computer has. The limits that Linux enforces are tried where there is a systemd user session;
# the rest runs anywhere.
set -uo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT" || exit 1

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
failures=0
ok() { c_ok "$1"; }
bad() {
  c_err "$1"
  failures=$((failures + 1))
}
expect() { # what, expected, got
  if [ "$2" = "$3" ]; then ok "$1"; else bad "$1: expected \"$2\", got \"$3\""; fi
}
says() { # what, words, file
  if grep -Fq -- "$2" "$3"; then ok "$1"; else bad "$1: \"$2\" is not in: $(cat "$3")"; fi
}

# The guard is off in GitHub Actions, and may be active around this very test.
unset BRAGNAN_GUARD_ACTIVE BRAGNAN_GUARD_MEMORY_MB BRAGNAN_GUARD_CPUS BRAGNAN_GUARD_JOBS CARGO_BUILD_JOBS VITEST_MAX_WORKERS
export BRAGNAN_GUARD=1 BRAGNAN_GUARD_WAIT=0 BRAGNAN_GUARD_LOCK="$tmp/lock" BRAGNAN_GUARD_SAMPLE=0.1
computer() { # folder, memory in GiB, available in MiB
  mkdir -p "$1/pressure"
  printf 'MemTotal: %s kB\nMemAvailable: %s kB\n' $(($2 * 1048576)) $(($3 * 1024)) >"$1/meminfo.new"
  mv "$1/meminfo.new" "$1/meminfo"
  printf 'some avg10=0.00 avg60=0.00\nfull avg10=0.00 avg60=0.00\n' >"$1/pressure/memory"
}
guard() { scripts/guard.sh "$@"; }
later() { # waits for a file, at most 10 seconds
  for _ in $(seq 100); do
    [ -e "$1" ] && return 0
    sleep 0.1
  done
  return 1
}

computer "$tmp/roomy" 32 24000
export BRAGNAN_GUARD_PROC="$tmp/roomy"

for scope in 0 1; do
  export BRAGNAN_GUARD_SCOPE="$scope"
  if [ "$scope" = 0 ]; then
    echo "Limits that are watched (macOS, containers)"
  else
    echo "Limits that Linux enforces"
    if ! systemd-run --user --scope --quiet --collect true 2>/dev/null; then
      c_warn "no systemd user session here: not tried"
      continue
    fi
  fi

  out="$(echo typed | guard run -- cat 2>/dev/null)"
  expect "the command reads the input and writes the output" typed "$out"
  guard run -- bash -c 'exit 7' 2>/dev/null
  expect "its exit status is kept" 7 $?
  out="$(guard run -- bash -c 'echo "$CARGO_BUILD_JOBS $VITEST_MAX_WORKERS $BRAGNAN_GUARD_MEMORY_MB"' 2>/dev/null)"
  cores="$(nproc)"
  jobs=$((cores / 2 < 1 ? 1 : cores / 2))
  [ "$jobs" -le 7 ] || jobs=7
  expect "compilers and test runners are told how many jobs fit" "$jobs $jobs 15808" "$out"
  if [ "$cores" -gt 1 ] && command -v taskset >/dev/null; then
    expect "half of the processors stay free" $((cores / 2)) "$(guard run -- nproc 2>/dev/null)"
  fi
  expect "a guarded command inside a guarded one runs straight away" inner \
    "$(guard run -- scripts/guard.sh run -- echo inner 2>/dev/null)"

  # Memory gets short while the command and its children run.
  computer "$tmp/shrinking" 32 24000
  rm -f "$tmp/child"
  (
    later "$tmp/child"
    computer "$tmp/shrinking" 32 500
  ) &
  BRAGNAN_GUARD_PROC="$tmp/shrinking" guard run --name shrinking -- \
    bash -c 'sleep 60 & echo $! >"$1.new"; mv "$1.new" "$1"; wait' _ "$tmp/child" 2>"$tmp/said"
  expect "a command is stopped when memory gets short" 75 $?
  says "and the reason is given" "the computer had only 0.5 GiB of memory left" "$tmp/said"
  sleep 0.3
  if kill -0 "$(cat "$tmp/child")" 2>/dev/null; then bad "its children are stopped too"; else ok "its children are stopped too"; fi
  wait

  # Everything waits for memory: a danger when little is left, the command's own limit otherwise.
  waiting='some avg10=60.00 avg60=0.00\nfull avg10=50.00 avg60=0.00\n'
  computer "$tmp/waiting" 32 6000
  # shellcheck disable=SC2059 # the text is ours
  printf "$waiting" >"$tmp/waiting/pressure/memory"
  computer "$tmp/held" 32 24000
  # shellcheck disable=SC2059
  printf "$waiting" >"$tmp/held/pressure/memory"
  expect "a command held at its own limit does not pass for a computer in trouble" finished \
    "$(BRAGNAN_GUARD_PROC="$tmp/held" guard run -- bash -c 'sleep 1; echo finished' 2>/dev/null)"
  computer "$tmp/held" 32 24000
  rm -f "$tmp/begun"
  (
    later "$tmp/begun"
    cp "$tmp/waiting/pressure/memory" "$tmp/held/pressure/memory"
    cp "$tmp/waiting/meminfo" "$tmp/held/meminfo.new"
    mv "$tmp/held/meminfo.new" "$tmp/held/meminfo"
  ) &
  BRAGNAN_GUARD_PROC="$tmp/held" guard run -- bash -c 'touch "$1"; sleep 60' _ "$tmp/begun" 2>"$tmp/said"
  expect "it is stopped when the rest of the computer waits too" 75 $?
  says "and the reason is given" "the whole computer was waiting for memory" "$tmp/said"
  wait
  if [ "$scope" = 1 ]; then
    # On a disk: /tmp may be in memory. Each part reaches the disk before the one after it: what still
    # waits to be written does count, and a slow disk would let it grow past the limit.
    file="$(mktemp -p /var/tmp)"
    BRAGNAN_GUARD_MEMORY_MB=100 guard run --name files -- \
      bash -c 'dd if=/dev/zero of="$1" bs=8M count=50 oflag=dsync status=none; for _ in 1 2 3; do cat "$1" >/dev/null; done' _ "$file" 2>"$tmp/said"
    expect "files read and written do not count as memory it needs" 0 $?
    rm -f "$file"
    BRAGNAN_GUARD_MEMORY_MB=100 guard run --name greedy -- bash -c 'head -c 300m /dev/zero | tail >/dev/null' 2>"$tmp/said"
    expect "a command over its limit fails, alone" 137 $?
    says "and the reason is given" "went over its 0.1 GiB" "$tmp/said"
    guard run -- bash -c 'setsid sleep 60 >/dev/null 2>&1 & echo $! >"$1"' _ "$tmp/left" 2>/dev/null
    sleep 0.3
    if kill -0 "$(cat "$tmp/left")" 2>/dev/null; then bad "what it leaves running ends with it"; else ok "what it leaves running ends with it"; fi
  else
    BRAGNAN_GUARD_MEMORY_MB=20 guard run --name greedy -- bash -c 'head -c 60m /dev/zero | { tail >/dev/null; sleep 5; } & a=$(head -c 60m /dev/zero | tr "\0" x); sleep 20; echo ${#a}' >/dev/null 2>"$tmp/said"
    expect "a command over its limit is stopped" 75 $?
    says "and the reason is given" "over its limit of 0.0 GiB" "$tmp/said"
  fi
done

export BRAGNAN_GUARD_SCOPE=0
echo "The start"
computer "$tmp/full" 32 9000
BRAGNAN_GUARD_PROC="$tmp/full" guard run --name big -- touch "$tmp/started" 2>"$tmp/said"
expect "nothing starts without room" 75 $?
says "and the reason is given" "not enough free memory for big" "$tmp/said"
if [ -e "$tmp/started" ]; then bad "the command was not run"; else ok "the command was not run"; fi
BRAGNAN_GUARD_PROC="$tmp/full" BRAGNAN_GUARD_MEMORY_MB=4096 guard run -- true 2>/dev/null
expect "a limit asked for does not make room" 75 $?
BRAGNAN_GUARD_PROC="$tmp/roomy" guard room 8192
expect "there is room for a virtual machine of 8 GiB" 0 $?
BRAGNAN_GUARD_PROC="$tmp/full" guard room 8192 2>/dev/null
expect "or there is not" 75 $?
(
  later "$tmp/waited"
  computer "$tmp/full" 32 24000
) &
(
  sleep 0.5
  touch "$tmp/waited"
) &
expect "a command waits for room" ran "$(BRAGNAN_GUARD_WAIT=30 BRAGNAN_GUARD_PROC="$tmp/full" guard run -- echo ran 2>/dev/null)"
wait

if command -v flock >/dev/null; then
  echo "The queue"
  guard run --name first -- bash -c 'touch "$1/first"; sleep 2; touch "$1/first-done"' _ "$tmp" 2>/dev/null &
  later "$tmp/first"
  guard run --name second -- true 2>"$tmp/said"
  expect "a second command does not run beside the first" 75 $?
  says "and is told which one is running" "first, process" "$tmp/said"
  guard run --alongside -- true 2>/dev/null
  expect "a server does not wait for it" 0 $?
  says "the status shows it" "first, process" <(guard status)
  BRAGNAN_GUARD_WAIT=30 guard run --name third -- test -e "$tmp/first-done" 2>/dev/null
  expect "a command that waits starts once the first one has ended" 0 $?
  wait
  says "then nothing is running" "Running:   nothing" <(guard status)
fi

echo "Switching it off"
expect "BRAGNAN_GUARD=0 runs the command as it is" "none " \
  "$(BRAGNAN_GUARD=0 guard run -- bash -c 'echo "${CARGO_BUILD_JOBS:-none} $BRAGNAN_GUARD_CPUS"' 2>&1)"
expect "so do GitHub's runners" none \
  "$(BRAGNAN_GUARD='' GITHUB_ACTIONS=true guard run -- bash -c 'echo "${CARGO_BUILD_JOBS:-none}"' 2>&1)"
expect "where no number of jobs is imposed" "" "$(BRAGNAN_GUARD='' GITHUB_ACTIONS=true guard jobs)"

echo "Nothing goes around it"
heavy='\$\(CARGO\) (build|check|clippy|test|run)|pnpm .*(test|build|lint|typecheck|prettier|dev)([ ;]|$)|docker (build|buildx)|\.py( |$)'
around="$(grep -nE "^	.*($heavy)" make/*.mk | grep -vE '\$\(GUARD(_SERVER)?\)' || true)"
expect "every heavy make target is guarded" "" "$around"
for script in scripts/*.sh; do
  case "$script" in
    # Guarded by who calls them, or on a copy of the repository without the guard.
    scripts/guard.sh | scripts/test-guard.sh | scripts/vm.sh | scripts/release-prepare.sh | scripts/test-release.sh | scripts/prune-build.sh | scripts/lib.sh) continue ;;
  esac
  if grep -qE 'host_cargo|next build|pnpm build|playwright/cli|docker build' < <(grep -vE '^[[:space:]]*#' "$script") \
    && ! grep -q '^under_guard\|under_guard -- "\$@"' "$script"; then
    bad "$script starts heavy work without under_guard"
  fi
done

if [ "$failures" -gt 0 ]; then
  echo "$failures failed"
  exit 1
fi
echo "all passed"
