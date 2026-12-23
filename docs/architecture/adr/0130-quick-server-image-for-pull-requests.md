# ADR-0130: Pull requests install a server image built without link-time optimization

- Status: accepted
- Date: 2026-12-23

## Context

A pull request still waits for its required check: over the 300 runs of 2026-12-14 to 2026-12-23, a run that
passed took 34.5 minutes (the median), and one in ten took more than 45. A run that failed said so after 33 minutes.

The longest job is the one that installs Bragnan from its images (28 to 36 minutes). 19 to 25 of them compile the
server image, although its dependencies come from the build cache (ADR-0080). In the run measured:

| Part of the server image's build | Time |
|---|---|
| The API: Bragnan's crates, then one program linked | 10 min 10 s |
| The worker and the CLI: the same crates with their features, then two programs linked | 12 min 26 s |
| The sandbox controller | 27 s |

Each of the three large programs is linked with link-time optimization, which goes through the code of every
dependency again: about five minutes each on the four processors of a runner. The next longest job, the end-to-end
story, takes 25 minutes, so nothing else shortens a run before this does.

## Decision

- **A profile `release-quick`** in `Cargo.toml`: the release profile without link-time optimization, and with sixteen
  code generation units instead of four. The optimization level, the stripped symbols and the unwinding are those of
  `release`: the programs do the same.
- **`deploy/docker/server.Dockerfile` takes the profile as a build argument**, `PROFILE`, which is `release` unless
  given. Every published image is built with `release`, as before. The job of a pull request that installs Bragnan
  and tests the installer, the platform templates and the all-in-one image builds with `release-quick`.
- **The dependencies are a stage of their own**, `deps`. On `main`, `images.yml` builds that stage with
  `release-quick` and keeps it in the build cache under the tag `server-pull-request-amd64`; pull requests read it,
  then the tag of the published profile for the layers both share.
- **`scripts/e2e.sh` says how long each part before the first test took**, to know what to shorten next.

## What is no longer checked before a merge

That the three programs compile and link with link-time optimization. It is checked:

- on `main` at every merge, by `images.yml`, which builds the published images; a version is tagged from `main`, so
  never before that build;
- in a pull request that changes an image definition or a lock file, by the image scan of `security.yml`, which builds
  the server image with the published profile.

A pull request never ran the published image itself: `images.yml` builds it again on `main`, for both architectures.

## Considered

- **A merge queue, with fewer checks in the pull request and all of them in the queue.** GitHub gives each queued pull
  request a run of its own: merging several at once does not test them in one run. The time until a merge would be
  the short checks plus the whole suite, longer than today.
- **A `dev` branch.** ADR-0080 holds: failures would come when several changes are mixed.
- **One build for the API, the worker and the CLI.** Their crates would be compiled once, and the API would carry
  the local models it does not use.

## Consequences

- Measured in the run of the pull request that made this change, on the four processors of a runner: Bragnan's
  crates and its four programs compile in 10 min 39 s with `release-quick`, against 23 min 7 s with `release`. That
  run also compiled the dependencies of the new profile from nothing, in 7 min 47 s, which later ones take from the
  build cache.
- Measured once `main` had written that cache, by running the installer job of the same pull request again: 21.8
  minutes, 11.3 of them for the server image, against 28 to 36 minutes before.
- Before its first test, the end-to-end job spends 197 s on the example apps, the `bragnan` command and the app
  catalog, 79 s on the three servers and 44 s on the web app, then 15 minutes on its 93 tests.
- Which checks a pull request runs does not change: ADR-0080 holds, except for the profile of this one image.
- The first build after a manifest, lock file or toolchain change compiles the dependencies once for each profile.
- The three `cargo chef cook` commands and the three `cargo build` commands of the Dockerfile take the same profile:
  one that is given to the first only would compile every dependency again.
- The end-to-end story is now the longest job. It is one sequential story on one instance: making it shorter means
  splitting it into stories that do not depend on one another.
