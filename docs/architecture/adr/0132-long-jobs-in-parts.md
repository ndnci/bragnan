# ADR-0132: The longest jobs of a pull request run in parts, and the Rust tests compile each crate once

- Status: accepted
- Date: 2026-12-23

## Context

Since ADR-0131, a pull request that takes the short way waits for its longest remaining job: the Rust tests (18.4
minutes in the run measured), then the static demo (15.8). In the Rust tests job:

| Part of the job | Time |
|---|---|
| The example apps, packaged with the `bragnan` command | 4.1 min |
| Compiling the tests | 5.4 min |
| Running 236 test programs, one after the other | 7.9 min |

The first line compiled every crate of the workspace, and the second compiled them all again. Packaging an app
needs the `bragnan` command, built with `cargo run -p bragnan-cli`; the tests are built with `cargo test
--workspace`. Cargo gives a dependency the features that the packages of one command ask for, and the tests of
`crates/apps` ask tokio for `test-util`: tokio is another build in each command, and so is everything that uses it.

The static demo spends 14 of its minutes on 122 tests, two at a time on the four processors of a runner.

## Decision

- **The Rust tests job no longer builds the `bragnan` command.** It builds the WebAssembly modules of the example apps
  only. The one test that read the packaged habits example packages it itself from the app's folder, with the
  function the command calls, and is no longer skipped when the package is missing. The check that the OpenAPI
  document matches the code moves to the job that builds the command for the example apps.
- **The Rust tests run in two parts, on two runners.** The first has the unit tests, the example programs, the
  documentation tests and half of the integration test programs; the second has the other half. The names of the
  integration test programs are sorted and dealt in turn (`.github/scripts/rust-test-part.sh`): a new one is in a part
  without anybody choosing.
- **Every command of both parts asks for the whole workspace** (`--workspace`, then `--test NAME` for each program):
  the dependencies get the same features in both, nothing is compiled twice, and one cache serves both. Asking for a
  crate alone (`-p`) would bring the two builds of tokio back.
- **The static demo runs in two halves**, with Playwright's `--shard`. Its tests do not depend on one another.

## Considered

- **cargo-nextest**, which runs the test programs side by side. It starts a process for each test: what a test
  program prepares once for its tests (a database template, a compiled module) would be prepared for each, and the
  tests would no longer run as they do on a workstation.
- **A part for each crate** (`-p bragnan-agent`, `-p bragnan-api`). The features differ from one crate to the other,
  so each part would need a cache of its own; the caches of the repository already fill the 10 GB GitHub keeps.
- **`test-util` for every build of tokio**, so that the command and the tests share one. The programs that are
  published would carry a feature made for tests.

## Consequences

- A test program still runs alone on its runner, with its tests side by side, as on a workstation: what changes is
  which runner.
- Each part compiles the crates once more than one job did; that is what the second runner costs.
- On a workstation nothing changes: `make test` and `cargo test -p <crate>` are what they were. Building the command
  and then the tests of the whole workspace still compiles the crates twice there.
- The job that checks the example apps now also fails when the OpenAPI document is behind the code.
