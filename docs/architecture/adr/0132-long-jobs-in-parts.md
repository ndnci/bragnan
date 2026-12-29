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

The end-to-end story is the longest job of all: 24 to 25 minutes, of which 16 are its 93 stories, told one after the
other on one instance. A full run and every pull request that changes the story wait for it.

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
- **The static demo runs in four parts**, with Playwright's `--shard`. Its tests do not depend on one another. It ran in two
  until 2026-12-29: with the tests added since, the first took 13 to 20 minutes against 8 to 13 for the second, and two
  pull requests were stopped at the limit of 20 minutes with every test passed until then. In three, the first still took
  17 minutes, 14 of them for its tests against 7 for each of the others: the slow tests follow one another at the
  beginning, and Playwright deals the tests by their number, not by their time.
- **CI tells the end-to-end story in three parts, on three runners**, each on an instance of its own. `E2E_PART`
  chooses the part; without it `scripts/e2e.sh` tells the whole story, as on a workstation before. The story's file
  is not cut: a part is what lies between two stories named in `apps/web/e2e/parts.ts`, so a new story belongs to
  the part it is written in. Four stories begin every part (the administrator, the setup assistant, the tour, a
  model), and four run elsewhere than where they are written, each named there with what it leaves for a later one.
- **What a check needs is in its own story, not in what another one left.** The first run in parts failed, rightly:
  the account button shows the initials of somebody without a picture, and its name did not hold them (WCAG 2.5.3).
  The whole story gave the person a drawn avatar before its accessibility check, and never asked. The button is
  repaired, and the question is now asked in the story every part begins with, before any avatar.

## Considered

- **cargo-nextest**, which runs the test programs side by side. It starts a process for each test: what a test
  program prepares once for its tests (a database template, a compiled module) would be prepared for each, and the
  tests would no longer run as they do on a workstation.
- **A part for each crate** (`-p bragnan-agent`, `-p bragnan-api`). The features differ from one crate to the other,
  so each part would need a cache of its own; the caches of the repository already fill the 10 GB GitHub keeps.
- **`test-util` for every build of tokio**, so that the command and the tests share one. The programs that are
  published would carry a feature made for tests.

- **Two parts of the end-to-end story.** The third part is what brings the story under the installer's 20 to 22
  minutes with room to spare; with two parts cut where the three are, the longer one would take about as long as the
  installer.
- **One job that builds the programs for the three parts.** What a part prepares (5 to 6 minutes of compiling, 1 of
  building the web app) would be done once, but several gigabytes would go from one runner to three, and a part could
  no longer be told with the one script a workstation runs.

## Measured

On the pull requests that made the change, each job on a runner of its own:

| Job | Before | After | Runner minutes, before and after |
|---|---|---|---|
| Rust tests | 18.4 min | 10.0 and 7.8 min | 18.4, then 17.8 |
| Static demo | 15.8 min | 9.9 and 6.9 min | 15.8, then 16.8 |
| End-to-end story | 24 to 25 min | 12.6 to 15.9 min each | 25, then 41 to 47 |

A part of the end-to-end story prepares its instance for 9 to 10 minutes before it tells 5 to 6 minutes of stories:
that is why three parts cost 20 runner minutes more than one, and why a fourth would gain little.

A full run still waits for the installer, 20 to 22 minutes: the end-to-end story is no longer what it waits for.

## Consequences

- **Parts cost runners, and the repository has 20 at a time** (GitHub's limit for a free organization; 60 with the
  Team plan). On 2026-12-23, with three sessions of agents at work, 517 runs used 10,400 runner minutes; in 15 of 59 CI
  runs a job waited more than 5 minutes for a runner, in 10 more than 10 minutes. What ADR-0131 leaves to the merge
  saves 26 runner minutes on average for each run of a maintainer's pull request; the three parts of the end-to-end story
  take back 20 in each run that tells it. If jobs wait for runners more often than people wait for a long job, the
  parts of the story are the first thing to take back: `PARTS` and the starts in `apps/web/e2e/parts.ts`, and the
  matrix of the job.
- Stories of the end-to-end story meet what the stories of their own part left, no longer those of every story
  before them. The third part keeps its files on the disk, not in the bucket the second part moves them to; the
  second and third parts run without the search model and the prices that the first one sets.

- A test program still runs alone on its runner, with its tests side by side, as on a workstation: what changes is
  which runner.
- Each part compiles the crates once more than one job did; that is what the second runner costs.
- On a workstation nothing changes: `make test` and `cargo test -p <crate>` are what they were. Building the command
  and then the tests of the whole workspace still compiles the crates twice there.
- The job that checks the example apps now also fails when the OpenAPI document is behind the code.
