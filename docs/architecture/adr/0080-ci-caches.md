# ADR-0080: Pull requests run every check, with caches that only main writes

Status: Accepted · Date: 2026-12-19

## Context
A pull request waited 40 to 53 minutes for its required check. The checks themselves were not the
cause: jobs waited for one another, the server image was compiled three times per pull request, and
the caches meant to avoid compiling were often gone. GitHub keeps 10 GB of Actions caches per
repository and drops the ones read least recently; image layers filled it, and a cache saved by a
pull request serves that pull request alone while pushing out the ones of `main` that all of them
read. Runs of `main` were also cancelled by the next merge before they saved anything.

A `dev` branch with lighter checks, merged into `main` later with the full ones, was considered. It
moves failures to a moment when several changes are mixed, and with squash merges the two branches
diverge at every merge.

## Decision
- **Pull requests target `main` and run every check.** Speed comes from running jobs side by side
  and from building each thing once, not from checking less. (Since ADR-0131, a pull request from a
  branch of the repository leaves the end-to-end story and the installer to the full run of its merge.)
- **Only `main` writes caches; pull requests read them.** Rust caches stay in the Actions cache
  (`save-if` on `main`), and a run in progress on `main` is not cancelled.
- **The images' build cache lives in the registry**, in the `bragnan-buildcache` package, one tag
  per image and architecture. `images.yml` writes it from `main`; `ci.yml` and `security.yml` read
  it without an account, so pull requests from forks have it too. It holds layers built from this
  public repository and public build arguments, never a secret. A missing cache makes a build
  longer, it does not fail it. Each run of `main` deletes the versions that have had no tag for more
  than a day, so the package keeps about one cache per image and architecture.
- **The server image compiles its dependencies in a layer of their own** with `cargo-chef` (the
  official release, pinned by version and checksum), with the same release profile as the published
  image (pull requests build it with a quicker profile since ADR-0130). The worker and the CLI, which have the same features, are compiled together; the API and
  the sandbox controller keep their own build, without the local models. The layer changes with the
  manifests, the lock file or the toolchain. Build arguments that differ between `main` and pull
  requests are declared after it.

## Consequences
- Measured on four cores: 1092 s to compile the server image's programs from nothing, 621 s with the
  dependencies ready. The rest is Bragnan's own crates and the link-time optimization.
- The first build after a dependency or toolchain change compiles everything again.
- The three `cargo chef cook` commands of `deploy/docker/server.Dockerfile` must keep the same
  packages and features as its three `cargo build` commands, or the layer stops being reused.
- Building the server image again on a workstation reuses the dependencies, but compiles all of
  Bragnan's crates: the build no longer keeps a `target` folder in a Docker cache mount.
- The image scan of a pull request runs only when an image definition or a lock file changes.
  `main` and the weekly run always scan.
