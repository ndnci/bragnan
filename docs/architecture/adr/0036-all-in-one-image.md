# ADR-0036: An all-in-one image beside the multi-container install

Status: Accepted · Date: 2026-12-11

## Context
Bragnan runs as four services: PostgreSQL, the API, the worker and the web app (ADR-0001). The
installer and the platform templates run them as four containers. That is the right shape for a
server, but it asks a lot of someone who only wants to try Bragnan, or whose platform deploys "a
Docker image" more easily than a Compose file. Relaynest, from the same organization, ships both:
one image for the quick path, separate images for the custom one.

## Decision
- Publish `ghcr.io/<owner>/bragnan`, one image with the four services, next to the existing
  images. Same version tags, same signatures, amd64 and arm64.
- **Assembled, not rebuilt.** The image copies the binaries of `bragnan-server` and the web app
  (with its Node.js) of `bragnan-web` of the same version. Both paths run the same code.
- **PostgreSQL 17 with pgvector from Debian trixie**, the same major version as the Compose
  install, listening on the loopback only; its files, the stored files, the secrets and the
  backups live in one volume, `/data`.
- **s6-overlay** (pinned, checksums verified) starts the services in order and restarts them.
  Each runs as its own user: `postgres`, `bragnan` (uid 10001, as in the server image), `node`.
  The vault master key is readable by `bragnan` only; the database password by root only, and
  given to the API and the worker in their environment by their start scripts.
- **The web app keeps its build.** Its proxy was built for `http://api:8080`; the first step of
  each start adds `127.0.0.1 api` to `/etc/hosts` (or tells the operator to start with
  `--add-host`), instead of building another web image.
- **First administrator from the console**: `bragnan admin create` (also used by the
  installer). The setup link stays, printed in the log.
- **Backups in the installer's format** (`database.dump`, `objects.tar`, `manifest.json`, and the
  master key only when encrypted with age): `bragnan-backup` and `bragnan-restore`. A backup moves
  between the two ways of running Bragnan.

## Consequences
- One more image to build and sign per release; it adds no compilation.
- What the all-in-one image does not do is said where people choose: no code sandbox, browser or
  voice service (they need the container engine), no per-service read-only file systems or
  dropped capabilities, the database is not on a network of its own. The installer remains the
  recommended way for a long-lived server with those features.
- A future move to another PostgreSQL major version needs a backup and a restore; release notes
  must say so.
- `scripts/test-aio.sh` (`make test-aio`, in CI) checks first start, the console administrator,
  restart with the same key, plain and encrypted backups, and restores.
