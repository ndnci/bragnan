# Running Bragnan with Docker Compose

[`deploy/compose/compose.yml`](../../deploy/compose/compose.yml) runs a production instance: PostgreSQL with pgvector, the API, the
worker and the web app, plus Caddy for automatic HTTPS if you want it. The
[installer](install.md) prepares all of this for you, and backs it up and restores it; this page
describes what it does, for people who prefer to do it by hand. Templates for Coolify, Dokploy
and OpenShip are described in [Platforms](platforms.md).

## What runs where

| Service | Image | Networks | Published |
|---|---|---|---|
| `postgres` | `pgvector/pgvector` | internal | no |
| `api` | `bragnan-server` | internal, egress | no |
| `worker` | `bragnan-server` (`bragnan-worker`) | internal, egress | no |
| `web` | `bragnan-web` | internal, edge | `127.0.0.1:3000` by default |
| `caddy` (profile `tls`) | `caddy` | edge | 80, 443 |

- The `internal` network has no route out: the database is never reachable from outside. The API
  and the worker also join `egress`, for model providers, sign-in providers, mail and webhooks;
  each of these calls still goes through the egress guard.
- The server containers run as user 10001 with a read-only root file system, no capabilities, no
  privilege escalation, and memory and process limits. Data lives in the named volumes `pgdata`
  and `objects`; `docker compose down` keeps them.
- The browser talks only to the web app, which forwards `/api` to the API. Client addresses are
  taken from `X-Forwarded-For` (see the threat model for how forged entries are ignored),
  past the proxies you trust: see [Behind Cloudflare](install.md#behind-cloudflare).

## By hand

1. Create a directory and copy `compose.yml`, `Caddyfile` and `initdb/` from [`deploy/compose`](../../deploy/compose).
2. Write `.env` there (mode 600) with at least:

   ```sh
   BRAGNAN_PUBLIC_URL=https://bragnan.example.org   # the address people type
   POSTGRES_SUPERUSER_PASSWORD=<random>
   BRAGNAN_DB_OWNER_PASSWORD=<random, letters and digits>
   BRAGNAN_SERVER_IMAGE=ghcr.io/<owner>/bragnan-server
   BRAGNAN_WEB_IMAGE=ghcr.io/<owner>/bragnan-web
   BRAGNAN_VERSION=<a released version>
   ```

   Optional settings (mail, single sign-on, files, rate limits) use the same names as
   [`.env.example`](../../.env.example). Secrets read from files (`*_FILE`) go in `secrets/` and are referenced as
   `/run/secrets/bragnan/<name>`.
3. Create the vault master key. Keep a copy somewhere safe: without it, the vault cannot be
   decrypted.

   ```sh
   mkdir -p secrets
   head -c 32 /dev/urandom | base64 > secrets/master.key
   sudo chown 10001:10001 secrets/master.key && sudo chmod 600 secrets/master.key
   ```

4. Start it: `docker compose up -d`. Add `--profile tls` with `BRAGNAN_DOMAIN` set to let Caddy
   obtain a certificate; otherwise put your own reverse proxy in front of `127.0.0.1:3000`.
   Optional services have their own profiles: `sandbox` ([code sandbox](sandbox.md)), `voice`
   ([voice](voice.md)), `tunnels` (the WireGuard and Tailscale [ways out](../guide/ways-out.md)) and `models` ([models that run on the server](local-models.md)).
5. Open the one-time setup link printed by the API: `docker compose logs api | grep setup`.

## Building the images yourself

`make docker-build` builds `bragnan-server` and `bragnan-web` for your machine;
`make docker-build-multiarch` builds them for amd64 and arm64. The web image fixes the API
address when it is built (`--build-arg BRAGNAN_API_URL=…`, default `http://api:8080`, the
`api` service). The server image includes what memory search needs to run a model on the server
(ONNX Runtime and a worker built with `local-embeddings`); `--build-arg FEATURES=` leaves it out
(see [local embeddings](local-embeddings.md)).
