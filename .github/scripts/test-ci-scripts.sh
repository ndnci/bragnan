#!/bin/sh
# Tests of what-runs.sh, branch-health.sh and wait-for-ci.sh: which jobs a pull request runs, what follows a
# full run, and when a commit may be published (ADR-0131); and of rust-test-part.sh, which shares the Rust
# tests between the parts of their job; of toolchain.sh; and of scripts/check-migrations.sh (ADR-0229). It also compares the two
# rust-toolchain.toml. Run by ci.yml. It needs jq.
#
#   sh .github/scripts/test-ci-scripts.sh
set -eu

dir=$(dirname "$0")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
failures=0

fail() {
  echo "FAIL: $1" >&2
  failures=$((failures + 1))
}

# what-runs.sh: NAME, the changed files, the expected `code kits e2e install`, then what differs from the
# ordinary pull request of a maintainer, as VARIABLE=value.
runs() {
  name=$1
  printf '%s\n' "$2" >"$tmp/files"
  expected=$3
  shift 3
  got=$(env HEAD_REPOSITORY=ndnci/bragnan REPOSITORY=ndnci/bragnan AUTHOR_KIND=User LABELS= BASE=main \
    BASE_STATE=success "$@" sh "$dir/what-runs.sh" "$tmp/files")
  flags=$(printf '%s\n' "$got" | sed -En 's/^(code|kits|e2e|install)=//p' | tr '\n' ' ')
  [ "$flags" = "$expected " ] || fail "what-runs, $name: got [$flags]"
  printf '%s\n' "$got" | grep -q '^why=.' || fail "what-runs, $name: no sentence"
}

runs "a change of the code leaves both long jobs to the merge" "crates/agent/src/lib.rs" "true false false false"
runs "the web app too" "$(printf 'apps/web/src/app/page.tsx\npackages/i18n/messages/en.json')" "true false false false"
runs "documentation only" "$(printf 'docs/operations/health.md\nREADME.md')" "false false false false"
runs "a lock file alone does not run the installer" "$(printf 'Cargo.lock\ncrates/core/Cargo.toml')" "true false false false"
runs "an end-to-end test" "$(printf 'crates/api/src/lib.rs\napps/web/e2e/presence.spec.ts')" "true false true false"
runs "the script of the end-to-end story" "scripts/e2e.sh" "true false true false"
runs "the tests of the static demo are not the end-to-end story" "apps/web/demo-e2e/demo.spec.ts" "true false false false"
runs "the installer" "deploy/install/install.sh" "true false false true"
runs "the compose file" "deploy/compose/compose.yml" "true false false true"
runs "the test of the installer" "scripts/test-install.sh" "true false false true"
runs "the test of an update" "scripts/test-update.sh" "true false false true"
runs "the workshop's image is a kit and an image" "deploy/docker/sandbox-workshop.Dockerfile" "true true false true"
runs "both" "$(printf 'apps/web/e2e/helpers.ts\ndeploy/docker/web.Dockerfile')" "true false true true"
runs "the workflow decides for both" ".github/workflows/ci.yml" "true false true true"
runs "this script too" ".github/scripts/what-runs.sh" "true false true true"
runs "another workflow does not" ".github/workflows/release.yml" "true false false false"
runs "a fork runs everything" "crates/agent/src/lib.rs" "true false true true" HEAD_REPOSITORY=someone/bragnan
runs "an unknown repository runs everything" "crates/agent/src/lib.rs" "true false true true" HEAD_REPOSITORY=''
runs "a program runs everything" "Cargo.lock" "true false true true" AUTHOR_KIND=Bot
runs "the label full-ci runs everything" "crates/agent/src/lib.rs" "true false true true" "LABELS=$(printf 'rust\nfull-ci')"
runs "another label does not" "crates/agent/src/lib.rs" "true false false false" LABELS=full-ci-later
runs "a base branch that fails runs everything" "crates/agent/src/lib.rs" "true false true true" BASE_STATE=failure
runs "a base branch nobody could read runs everything" "crates/agent/src/lib.rs" "true false true true" BASE_STATE=unknown
runs "no answer about the base branch runs everything" "crates/agent/src/lib.rs" "true false true true" BASE_STATE=''
runs "documentation only stays light when the base fails" "docs/index.md" "false false false false" BASE_STATE=failure

got=$(sh "$dir/what-runs.sh" | sed -En 's/^(code|kits|e2e|install)=//p' | tr '\n' ' ')
[ "$got" = "true true true true " ] || fail "what-runs, the run of a branch: got [$got]"

# branch-health.sh decide: CONCLUSION, ATTEMPT, then what to do.
decides() {
  got=$(sh "$dir/branch-health.sh" decide "$1" "$2")
  [ "$got" = "$3" ] || fail "branch-health, $1 at attempt $2: $got"
}

decides success 1 green
decides success 2 green
decides failure 1 again
decides timed_out 1 again
decides failure 2 red
decides failure 3 red
decides cancelled 1 nothing
decides skipped 1 nothing

# It never asks for a third attempt by itself, whatever the attempt.
for attempt in 2 3 4 10; do
  [ "$(sh "$dir/branch-health.sh" decide failure "$attempt")" != again ] || fail "branch-health asks again at attempt $attempt"
done

# wait-for-ci.sh --verdict: NAME, the runs of the commit, then the verdict.
verdict() {
  printf '{"workflow_runs": [%s]}\n' "$2" >"$tmp/runs.json"
  got=$(sh "$dir/wait-for-ci.sh" --verdict "$tmp/runs.json")
  [ "$got" = "$3" ] || fail "wait-for-ci, $1: $got"
}

run() {
  printf '{"event": "%s", "status": "%s", "conclusion": %s, "run_attempt": %s, "created_at": "%s"}' "$1" "$2" "$3" "$4" "$5"
}

verdict "no run yet" "" wait
verdict "only the run of a pull request" "$(run pull_request completed '"success"' 1 2026-12-23T10:00:00Z)" wait
verdict "still running" "$(run push in_progress null 1 2026-12-23T10:00:00Z)" wait
verdict "waiting for a runner" "$(run push queued null 1 2026-12-23T10:00:00Z)" wait
verdict "passed" "$(run push completed '"success"' 1 2026-12-23T10:00:00Z)" pass
verdict "passed the second time" "$(run push completed '"success"' 2 2026-12-23T10:00:00Z)" pass
verdict "failed once: its failed jobs are run again" "$(run push completed '"failure"' 1 2026-12-23T10:00:00Z)" wait
verdict "failed twice" "$(run push completed '"failure"' 2 2026-12-23T10:00:00Z)" fail
verdict "cancelled" "$(run push completed '"cancelled"' 1 2026-12-23T10:00:00Z)" fail
verdict "started by hand, passed" "$(run workflow_dispatch completed '"success"' 1 2026-12-23T10:00:00Z)" pass
verdict "started by hand, failed: nothing runs it again" "$(run workflow_dispatch completed '"failure"' 1 2026-12-23T10:00:00Z)" fail
verdict "the newest full run counts" \
  "$(run push completed '"failure"' 2 2026-12-23T10:00:00Z), $(run workflow_dispatch completed '"success"' 1 2026-12-23T12:00:00Z)" pass
verdict "a pull request's success does not hide a failure" \
  "$(run push completed '"failure"' 2 2026-12-23T10:00:00Z), $(run pull_request completed '"success"' 1 2026-12-23T12:00:00Z)" fail

# rust-test-part.sh: every name is in one part, and in one only, whatever the number of parts.
printf '%s\n' zeta alpha http_flow alpha apps browser "" training about >"$tmp/names"
for parts in 1 2 3 4; do
  : >"$tmp/all"
  part=1
  while [ "$part" -le "$parts" ]; do
    sh "$dir/rust-test-part.sh" "$part" "$parts" <"$tmp/names" >>"$tmp/all" || fail "rust-test-part, $part of $parts: no name"
    part=$((part + 1))
  done
  got=$(sed 's/^--test //' "$tmp/all" | LC_ALL=C sort | tr '\n' ' ')
  [ "$got" = "about alpha apps browser http_flow training zeta " ] || fail "rust-test-part, $parts parts: got [$got]"
done
grep -qv '^--test [a-z_]*$' "$tmp/all" && fail "rust-test-part prints something else than --test NAME"
# A part without a name would make cargo run everything: it is an error, like a part that does not exist.
if printf 'only\n' | sh "$dir/rust-test-part.sh" 2 2 >/dev/null 2>&1; then fail "rust-test-part accepts an empty part"; fi
if sh "$dir/rust-test-part.sh" 1 2 </dev/null >/dev/null 2>&1; then fail "rust-test-part accepts no name at all"; fi
if printf 'a\nb\n' | sh "$dir/rust-test-part.sh" 3 2 >/dev/null 2>&1; then fail "rust-test-part accepts part 3 of 2"; fi

# check-migrations.sh, in a repository of its own that has published 1 and 5.
check_migrations=$(cd "$dir/../../scripts" && pwd)/check-migrations.sh
migrations() { # NAME, pass or refuse, then what is done to the folder of the migrations
  rm -rf "$tmp/repository"
  mkdir -p "$tmp/repository/crates/db/migrations"
  git init -q "$tmp/repository"
  got=$(
    cd "$tmp/repository/crates/db/migrations"
    git config user.name t
    git config user.email t@example.org
    git config commit.gpgSign false
    git config tag.gpgSign false
    git config core.hooksPath /dev/null
    echo one >20270101000001_one.sql
    echo five >20270105000001_five.sql
    git add .
    git commit -qm "feat: one and five"
    git tag v0.1.0
    eval "$3"
    if "$check_migrations" >/dev/null 2>&1; then echo pass; else echo refuse; fi
  )
  [ "$got" = "$2" ] || fail "check-migrations, $1: got $got"
}
migrations "nothing new" pass ":"
migrations "a new one after the last" pass "echo six >20270106000001_six.sql"
migrations "a new one before the last" refuse "echo three >20270103000001_three.sql"
migrations "the same, committed" refuse \
  "echo three >20270103000001_three.sql; git add .; git commit -qm 'feat: three'"
migrations "a published one changed" refuse "echo other >20270101000001_one.sql"
migrations "a published one removed" refuse "git rm -q 20270101000001_one.sql"
migrations "a published one renamed" refuse "git mv 20270105000001_five.sql 20270106000001_five.sql"
migrations "no version published" refuse "git tag -d v0.1.0 >/dev/null"

# lost-upload.sh: once, and only for a layer the registry lost.
lost='#30 ERROR: failed to push ghcr.io/example/image: unknown: blob unknown to registry - sha256:0123'
lost_upload() { # NAME, ATTEMPT, LOG, what is expected
  got=$(printf '%s\n' "built" "$3" "done" | sh "$dir/lost-upload.sh" "$2")
  [ "$got" = "$4" ] || fail "lost-upload, $1: got $got"
}
lost_upload "a layer lost" 1 "$lost" again
unread='ERROR: failed to solve: failed to copy: could not fetch content descriptor sha256:0123 (application/vnd.oci.image.layer.v1.tar+gzip) from remote: not found'
lost_upload "a layer not found" 1 "$unread" again
lost_upload "a layer lost twice" 2 "$lost" nothing
lost_upload "a build that fails" 1 "ERROR: process did not complete successfully: exit code: 1" nothing

# toolchain.sh: a rustup that fails FAILS times, then works; it ends after four tries.
mkdir "$tmp/bin"
cat >"$tmp/bin/rustup" <<'RUSTUP'
#!/bin/sh
echo x >>"$TRIES"
[ "$(wc -l <"$TRIES")" -gt "$FAILS" ]
RUSTUP
chmod +x "$tmp/bin/rustup"
toolchain() { # NAME, how many times it fails, what is expected, in how many tries, then the targets
  : >"$tmp/tries"
  name=$1 fails=$2 expected="$3 $4"
  shift 4
  if PATH="$tmp/bin:$PATH" TRIES="$tmp/tries" FAILS=$fails TOOLCHAIN_WAITS="0 0 0" sh "$dir/toolchain.sh" "$@" 2>/dev/null; then
    got=installed
  else
    got=failed
  fi
  tries=$(wc -l <"$tmp/tries" | tr -d ' ')
  [ "$got $tries" = "$expected" ] || fail "toolchain, $name: $got in $tries"
}
toolchain "at once" 0 installed 1
toolchain "the network comes back" 2 installed 3
toolchain "nothing comes" 9 failed 4
# With a target to build for, the toolchain and the target are one try.
toolchain "the target at once" 0 installed 2 aarch64-apple-darwin
toolchain "the first try fails" 1 installed 3 aarch64-apple-darwin

# The workspace of the desktop app names the version of Rust a second time, for Dependabot: its rust-toolchain.toml.
channel() { sed -n 's/^channel = //p' "$dir/../../$1"; }
[ "$(channel rust-toolchain.toml)" = "$(channel apps/desktop/src-tauri/rust-toolchain.toml)" ] ||
  fail "rust-toolchain.toml and apps/desktop/src-tauri/rust-toolchain.toml name two versions of Rust"

if [ "$failures" -gt 0 ]; then
  echo "$failures failed" >&2
  exit 1
fi
echo "ok"
