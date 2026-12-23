# ADR-0131: A maintainer's pull request leaves the long jobs to the full run of its merge, and no version goes out without that run

- Status: accepted
- Date: 2026-12-23

## Context

After ADR-0130, a pull request waits for its two longest jobs: the end-to-end story (22 to 25 minutes) and the
installer (21 minutes). The next ones are the Rust tests (18) and the static demo (16). The maintainers' work is
written by AI agents, in many pull requests a day, and each one waits that long before the next can build on it.

ADR-0080 decided that a pull request runs every check, so that `main` never breaks. Measured on the 40 full runs of
`main` before this decision, it breaks all the same:

- 4 failed, although the pull request of each had passed every check: the same end-to-end test twice, one Rust test,
  the science kits;
- 4 never ran. A run in progress on `main` is not cancelled, but only one run could wait behind it: a merge that
  waited was replaced by the next merge.

A check that passes in a pull request says that the change works on the `main` it was built from, not on the
`main` it lands on. What says that `main` is good is the run of `main`.

## Decision

- **A pull request from a branch of the repository leaves the end-to-end story and the installer to the full run of
  its merge.** Only people who may write to the repository have a branch in it. It runs every other job, and
  **CI ok** stays the one required check.
- **It runs them itself** when it changes what they are made of (`apps/web/e2e/`, `apps/web/playwright.config.ts`,
  `scripts/e2e.sh` for the first; `deploy/`, the tests of the installer, of the all-in-one image and of the platform
  templates for the second; `ci.yml`, its actions and the script that decides for both), when it has the label
  `full-ci`, and when the newest finished full run of the branch it goes to did not pass. What cannot be read counts
  as a reason to run everything.
- **A pull request from a fork or from a program runs every job**, as before.
- **Every merge has a full run of its own**: the runs of a branch are grouped by commit, so none replaces another.
  Release branches (`release/**`) have them too, and a full run of any commit can be started by hand.
- **Somebody reads that run** (`main-health.yml`). A run that fails has its failed jobs run once more, and only once.
  If they fail again, an issue with the label `main-red` names the commit and the jobs; it is closed by the next
  full run that passes. A run that passed only the second time is written in an issue with the label
  `unstable-check`, so that the check is repaired.
- **No version without a full run that passed.** The Release workflow, and the Images workflow before it gives a
  version its tags, wait for the full run of the tagged commit and stop when it did not pass (`checked.yml`). There
  is no input that skips it.
- **The quick checks that were steps of the installer job** (the lint of the shell scripts, the installer's unit
  tests, the hooks, the guard, the dev VM's template) are a job of their own, in every pull request.
- The rules are three scripts with their tests, in `.github/scripts`: `what-runs.sh`, `branch-health.sh`,
  `wait-for-ci.sh`. The last one also says, on a workstation, when the run of a merge has ended.

## What is no longer checked before a merge

For a maintainer's pull request that changes neither: that the app still does in a browser what the end-to-end story
tells, and that the images build, install, update, back up and restore. Both are checked on `main` at every merge,
and before any version.

Over the last 99 merges of code by people, 39 changed neither of the two, 19 the end-to-end story only, 15 the
installer only and 26 both: the first group merges without the two long jobs, the others keep one or both.

## Considered

- **Running the end-to-end story in a pull request only when asked.** A third of the merges add or change an
  end-to-end test: one that never ran before its merge would break `main` often, and a red `main` sends every pull
  request back to every job.
- **The lock files as a reason to run the installer.** 26 of 80 merges change `Cargo.lock`. A dependency that
  compiles in the other jobs and not in the image is rare, and `main` builds the published images at every merge.
- **A `dev` branch, a merge queue.** ADR-0080 and ADR-0130 hold: one branch, and each merge checked alone, say which
  change broke it.
- **A rule that lets maintainers go around the required check.** It would skip every job, not the two long ones,
  and nothing would say so.

## Consequences

- A pull request that takes the short way waits for its longest remaining job: the Rust tests, 18 minutes when this
  was decided, then the static demo, 16. Making those two shorter is what shortens it next.
- `main` can be red for the time of one run. While it is, pull requests run every job, and nothing is published.
  The work of a pull request is done when the full run of its merge has passed, not at the merge.
- A version starts to be published about half an hour later than its tag: the time of the full run.
- A tag on a commit that has no full run (an older tag, a branch without runs) is published only after a full run
  started by hand on it.
- The decision is taken by the workflow of the pull request itself, like every check of a pull request: a fork's
  pull request, which could change it, is read by a maintainer before it merges, and runs every job unless it does.
- A full run of `main` no longer waits behind the previous one: two merges close together use twice the runners
  for a while.
- The cause of the four failures counted above is not known for each: a check that does not always give the same
  answer, or two changes that passed apart and not together. The issue `unstable-check` now names the first kind.
