#!/bin/sh
# Entry point of the sandbox runtime image (ADR-0025). Reads a tar archive on standard input into
# /work, runs the program with its time limit, then writes a tar archive of the results on standard
# output: .stdout, .stderr, .exit and out/. Nothing else is ever written to standard output.
set -u
umask 077
cd /work || exit 70
tar -x -f - --no-same-owner --no-same-permissions -m 2>/dev/null || exit 71
mkdir -p in out
lang=$(cat .lang 2>/dev/null)
limit=$(cat .timeout 2>/dev/null)
case "$limit" in '' | *[!0-9]*) exit 72 ;; esac
case "$lang" in
python) set -- python3 -I -B main.py ;;
node) set -- node main.js ;;
bash) set -- bash main.sh ;;
*) exit 72 ;;
esac
start=$(date +%s)
# TERM at the limit, KILL two seconds later for a program that ignores it.
timeout -k 2 "$limit" "$@" </dev/null >.stdout 2>.stderr
code=$?
end=$(date +%s)
if [ "$code" -eq 124 ] || { [ "$code" -ge 128 ] && [ $((end - start)) -ge "$limit" ]; }; then
  code=124
fi
echo "$code" >.exit
exec tar -c -f - .stdout .stderr .exit out
