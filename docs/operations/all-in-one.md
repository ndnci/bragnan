# All in one container

One image with PostgreSQL, the API, the worker and the web app, and one volume for everything they keep.

<!-- tabs -->

- [Server or VPS](install.md)
- [Windows](install-windows.md)
- [Mac](install-mac.md)
- [Linux](install-linux.md)
- [Coolify, Dokploy…](platforms.md)
- **Docker or Podman**

<!-- /tabs -->

## When to choose it

- **You already use Docker or Podman**, and want to try Bragnan in a minute, or to run it beside your other containers.
- **You have a proxy of your own** for the domain and HTTPS, or need neither.

It has no programs run by the assistant, no browser of its own and no voice on this machine. To have everything, choose your
[server](install.md) or your computer above: a backup taken here is restored there, so nothing you do in the meantime is lost.

## Start it

1. Start the container. It is one line, the same in a terminal of Linux or macOS and in PowerShell:

   ```sh
   docker run -d --name bragnan --restart unless-stopped -p 127.0.0.1:3000:3000 -v bragnan-data:/data ghcr.io/<owner>/bragnan:<version>
   ```

2. Create the first administrator. The password is asked without showing it:

   ```sh
   docker exec -it bragnan bragnan admin create --email you@example.org --name "Your name"
   ```

   Or use the one-time link the first start prints in the log (`docker logs bragnan`). It expires; `docker exec bragnan bragnan admin bootstrap-token` issues a new one.

3. Open `http://localhost:3000` and sign in.

It opens on this machine only; a reverse proxy on the same machine reaches it there, and `-p 3000:3000` opens it to your network.

### With Podman

The commands of this page are the same, with `podman` in the place of `docker`. One thing differs: Podman does not start containers again with
the machine by itself. Write `--restart always` in the first command, and turn on the service that does it:

```sh
sudo systemctl enable podman-restart.service   # Podman used as root
systemctl --user enable podman-restart.service && loginctl enable-linger   # Podman used without root
```

## Quick or custom

The same release ships both ways, with the same code. Pick by what you need:

|                                                            | All in one (this page)              | [Installer](install.md) or [Compose](docker-compose.md) |
| ---------------------------------------------------------- | ----------------------------------- | ------------------------------------------------------- |
| Start                                                      | one `docker run`                    | one command, on a Linux server                          |
| Needs                                                      | a container engine                  | Docker with Compose (the installer offers to add them)  |
| HTTPS                                                      | your reverse proxy or platform      | built in (Caddy), or your reverse proxy                 |
| Code sandbox, browser, voice                               | no                                  | yes                                                     |
| Hardening per service (read-only files, no capabilities)   | one container, services kept apart by user | yes                                          |
| Database                                                   | inside, on the loopback only        | its own container on an internal network               |
| Backups                                                    | `bragnan-backup`                    | `install.sh backup`                                     |

Backups have the same format in both, so you can move from one to the other: back up here,
install with the installer, and `install.sh restore` the file.

## What is in /data

| Path                    | What                                                                     |
| ----------------------- | ------------------------------------------------------------------------ |
| `postgres/`             | the database (PostgreSQL 17 with pgvector)                               |
| `objects/`              | the files people store                                                   |
| `secrets/master.key`    | the vault master key: **keep a copy**; without it, stored secrets are lost |
| `secrets/db-owner.password` | the database password, made on the first start                       |
| `backups/`              | what `bragnan-backup` writes                                             |

The first start creates the master key, or takes it from `BRAGNAN_MASTER_KEY` (32 random bytes,
base64) when you set it. After that the file wins.

## Settings

Everything in [`.env.example`](../../.env.example) can be passed with `-e`. The ones you are most
likely to set:

- `BRAGNAN_PUBLIC_URL`: the address people type. It must be `https://` unless it is `localhost`
  or `127.0.0.1`. Put your reverse proxy (or your platform's) in front of port 3000.
- Mail, when you do not set it in the app (Administration → Outgoing email): `BRAGNAN_SMTP_HOST`, `BRAGNAN_SMTP_PORT`, `BRAGNAN_SMTP_USERNAME`, `BRAGNAN_SMTP_FROM`
  and `BRAGNAN_SMTP_PASSWORD_FILE`.
- Single sign-on, when you prefer it here to Administration ([Settings](settings.md)): `BRAGNAN_OIDC_ISSUER`, `BRAGNAN_OIDC_CLIENT_ID`, `BRAGNAN_OIDC_CLIENT_SECRET_FILE`.

Settings ending in `_FILE` name a file. Put it under `/data/secrets` and let the server's user
(uid 10001) read it, for example
`docker exec bragnan sh -c 'chown 10001 /data/secrets/smtp.password && chmod 600 /data/secrets/smtp.password'`.

## Backups

```sh
docker exec bragnan bragnan-backup
docker cp bragnan:/data/backups/ ./bragnan-backups/
```

Plain backups leave the vault master key out; keep a copy of `/data/secrets/master.key`. To include
it, encrypt with [age](https://age-encryption.org):

```sh
docker exec -e BACKUP_AGE_RECIPIENT=age1… bragnan bragnan-backup
```

To restore (a backup taken here or by `install.sh backup`):

```sh
docker cp bragnan-20261211T101500Z.tar bragnan:/data/backups/
docker exec -it bragnan bragnan-restore /data/backups/bragnan-20261211T101500Z.tar
```

Nothing is deleted: a backup is taken first, the current database is kept under another name,
and the current files are moved aside in `/data`.

## Updates

Back up, then start the new version on the same volume; the database is migrated on start:

```sh
docker exec bragnan bragnan-backup
docker pull ghcr.io/<owner>/bragnan:latest
docker rm -f bragnan
docker run -d --name bragnan --restart unless-stopped -p 127.0.0.1:3000:3000 -v bragnan-data:/data ghcr.io/<owner>/bragnan:latest
```

The image keeps PostgreSQL 17. If a release moves to another major version of PostgreSQL, its
notes say so and the move goes through a backup and a restore.

## On Coolify, Dokploy and other platforms

Create a resource from a **Docker image**: `ghcr.io/<owner>/bragnan:<version>`, port `3000`, a
persistent volume on `/data`, your domain on the web port, and `BRAGNAN_PUBLIC_URL` set to that
https address. Then create the administrator from the platform's terminal with
`bragnan admin create`. [Coolify, Dokploy, OpenShip](platforms.md) also has templates with one
container per service.

## How it works

[`deploy/docker/all-in-one.Dockerfile`](../../deploy/docker/all-in-one.Dockerfile) takes the
binaries of the server image and the web app of the web image of the same version (nothing is
compiled again) and adds PostgreSQL 17 with pgvector from Debian. [s6-overlay](https://github.com/just-containers/s6-overlay)
starts and watches the services: PostgreSQL as `postgres`, listening on the loopback only; the
API on the loopback, as `bragnan`; the worker as `bragnan`; the web app on port 3000 as `node`.
Design: [ADR-0036](../architecture/adr/0036-all-in-one-image.md).
