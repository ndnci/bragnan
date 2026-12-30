# Installing Bragnan

Where do you want to install it?

<!-- tabs -->

- **Server or VPS**
- [Windows](install-windows.md)
- [Mac](install-mac.md)
- [Linux](install-linux.md)
- [Coolify, Dokploy…](platforms.md)
- [Docker or Podman](all-in-one.md)

<!-- /tabs -->

On a server, or a VPS you rent, Bragnan answers at any hour, from your phone and your computers, at an address of yours.

`install.sh` installs Bragnan on a Linux server, then updates it, backs it up, restores it and
removes it. It uses the production [Compose file](docker-compose.md); this page covers the
installer, and that page covers what runs.

## Install in one command

```sh
curl -fsSL @INSTALL_URL@ | sudo bash
```

<!-- if-short-install -->
::: details @INSTALL_HOST@ does not answer?
The same installer, straight from the latest release on GitHub:

```sh
curl -fsSL @REPOSITORY@/releases/latest/download/install.sh | sudo bash
```

@INSTALL_HOST@ only redirects to that file, and the installer checks itself against the
release's `SHA256SUMS` either way.
:::
<!-- /if-short-install -->

It asks what it needs on the terminal, even when piped:

1. **The domain name** for Bragnan. Leave it empty to try Bragnan on this machine only. With a
   domain, Caddy serves it over HTTPS; if ports 80 and 443 are already taken, it asks whether
   that is your own reverse proxy and installs behind it. When the domain does not point to the
   server yet, it shows the [records to create](#dns-records) and offers to look again. For a server at home,
   behind a router, answer `tailscale` or `cloudflare` instead: [no port to open](way-in.md).
2. **What is missing.** Without Docker, it offers to install Docker Engine and Compose with
   Docker's official script ([get.docker.com](https://get.docker.com)), to start Docker when it
   is stopped, and later to install `age` for encrypted backups. Nothing is installed without a
   yes, or `--install-deps`.
3. **The optional parts**: the [code sandbox](sandbox.md), the [search engine](web-search.md) of the
   assistant, the [model that searches memories by meaning](local-embeddings.md), [models that run on this
   server](local-models.md), how much the assistant does
   [without asking](../guide/autonomy.md), how the [home screen](settings.md#the-home-screen) is arranged and the
   [science kits](kits.md). Each can be added or changed later.
4. **The first administrator**, by default: email, name and a password typed without echo.
   Answer no to get a one-time setup link and create the account in the browser instead.

It ends on a summary: the address (a link you can click in most terminals), who signs in, the
install directory and the commands for later. Piped, it first downloads the same `install.sh` of
its release with `SHA256SUMS` and runs it only if the checksum matches.

Options go after `bash -s --`, for example on a server without a terminal:

```sh
curl -fsSL @INSTALL_URL@ |
  sudo bash -s -- --domain bragnan.example.org --install-deps --yes \
    --admin-email you@example.org --admin-name "Your name" --admin-password-file /root/bragnan-password
```

With `--yes`, a first install takes the search engine, which needs no account; `--no-search` leaves it out. The model of
memory search is a download of about 118 MB: it only comes with `--memory-search`.

::: details Check before you run (recommended for a production server)
Each release publishes `install.sh`, the deployment files `bragnan-deploy-<version>.tar.gz` and
`SHA256SUMS`, with the platform templates and the browser extension:

```sh
v=<version>
base=https://github.com/<owner>/bragnan/releases/download/v$v
curl -fsSLO "$base/install.sh" -fsSLO "$base/SHA256SUMS"
sha256sum --check --ignore-missing SHA256SUMS
less install.sh                 # it is meant to be read
chmod +x install.sh
./install.sh check              # changes nothing
sudo ./install.sh install
```

`SHA256SUMS` is signed with Sigstore by the release workflow, and every file has a build
provenance attestation: the release notes give the `cosign verify-blob` and
`gh attestation verify` commands that prove the files were built by this repository's workflow
from the release tag. The images are signed too (`cosign verify`, with cosign 3 or newer).
:::

The installer downloads the deployment files of its own release and checks them against
`SHA256SUMS`; a mismatch stops it before anything changes. Offline, give it the tarball:
`--bundle bragnan-deploy-<version>.tar.gz` (with its `.sha256` or `SHA256SUMS` beside it, or
`--sha256`). From a checkout, [`deploy/install/install.sh`](../../deploy/install/install.sh) takes the files of the checkout and
needs the images: `--image-prefix ghcr.io/<owner>`, or `--server-image` and `--web-image` for
images built with `make docker-build` (`--version dev`).

## What the installer checks, and what it offers to install

- Linux on amd64 or arm64, with 2 GB of memory (4 GB is comfortable) and 10 GB free. What the
  services actually use is measured in [Resource use](resources.md).
- Docker Engine with the Compose plugin, 2.20 or newer: offered when missing (Docker's script
  supports Debian, Ubuntu, Fedora, CentOS, RHEL and Raspberry Pi OS; elsewhere see
  [docs.docker.com/engine/install](https://docs.docker.com/engine/install/)). Rootless Docker
  works: the installer finds its socket and the group owning it; for the code sandbox, see
  [Docker without root](sandbox.md#docker-without-root). When only root can use Docker, the installer goes on through `sudo`.
  [Podman](podman.md) does as well, from 4.9 on: the installer takes it when it is there and Docker is not, or with `--engine podman`.
  With `--engine none`, Bragnan runs [without containers](without-containers.md), as services of the machine.
- To reach Bragnan from elsewhere: a domain name pointing at the machine, either for Caddy
  (ports 80 and 443 free) or for a reverse proxy you already run.
- `age` to encrypt backups: offered when a backup needs it.

## DNS records

With a domain, create these where you manage it (your registrar, Cloudflare…). The installer prints
them with the values of your server:

| Type | Name | Value |
|---|---|---|
| `A` | `bragnan.example.org` | the server's public IPv4 address |
| `AAAA` | `bragnan.example.org` | its public IPv6 address, only if it has one |

- **An old `AAAA` record that points elsewhere** makes the certificate fail even when the `A` record
  is right: remove it.
- You may answer "go on" and create the records later. Caddy tries again by itself, less and less
  often: until it succeeds the browser shows an error such as `ERR_SSL_PROTOCOL_ERROR`. To ask for the
  certificate at once, run `docker compose restart caddy` in the install directory.
- Behind NAT, as on many cloud servers, the machine does not know its public address. When the domain
  does not match, the installer asks `checkip.amazonaws.com`, then `ipv4.icanhazip.com`. When you ask
  it to look again, it also asks the public resolvers of Cloudflare and Google for the domain, whose
  answers are fresher than the server's own. `--yes` and runs without a terminal never wait.

### Behind Cloudflare

Bragnan works with Cloudflare's proxy (the orange cloud), with a few things to know:

1. Create the record as **DNS only** (grey cloud) until Bragnan opens with its certificate, then turn
   the proxy on.
2. In SSL/TLS, choose **Full (strict)**. With "Flexible", Cloudflare calls the server over HTTP and
   Caddy sends it back to HTTPS, without end.
3. Cloudflare refuses uploads over 100 MB on its free and Pro plans, whatever Bragnan accepts. Bragnan
   then says that the file is larger than allowed.
4. There is nothing to set for the visitors' addresses (the list of sessions, the limits on sign-in
   attempts): Bragnan recognises [Cloudflare's servers](https://www.cloudflare.com/ips/) and takes the
   address they pass along. **Administration → Network and trust → Proxies** turns that off, and adds other proxies
   or load balancers with a public address. With a reverse proxy of your own instead of the Caddy that Bragnan
   installs, make it add to `X-Forwarded-For` rather than replace it (nginx:
   `$proxy_add_x_forwarded_for`; Traefik: `forwardedHeaders.trustedIPs`).

## What it looks at first

`./install.sh check`, and every install or update, starts with the same checks and stops before
changing anything if one fails:

| Check | Stops when | Warns when |
|---|---|---|
| System | not Linux ([Windows](install-windows.md) and [Mac](install-mac.md) have their own way), or not amd64/arm64 | WSL without systemd |
| Memory, processors, disk | under 1.5 GB of memory or 2 GB free | under 4 GB, 2 cores, 10 GB |
| Docker, Compose | missing, not answering, Compose older than 2.20, after the offer to install them | |
| Install directory | not empty and not a Bragnan install | |
| Other services | | containers or web servers (nginx, Apache, Caddy, Traefik, HAProxy) run |
| Compose project | `--project` names one that exists | `bragnan` exists: another name is chosen |
| Web port | `--http-port` is in use | 3000 is in use: the next free port is chosen |
| HTTPS with Caddy | 80 or 443 is used by another program | the domain does not resolve, points elsewhere (also in part), or goes through Cloudflare's proxy |

### On a machine that already runs things

The installer never stops, reconfigures or removes anything that is not Bragnan's. When it finds
other services, it says so, asks before going on (`--yes` answers for you), and installs beside
them:

- its own Compose project, network and volumes, so names do not collide;
- the web app on `127.0.0.1` and a free port, so nothing is exposed;
- Caddy only with `--domain` and only if ports 80 and 443 are free. If another web server has
  them, it stops and tells you to use `--tls none` and point that server at the web app.

To publish Bragnan through your existing reverse proxy, forward the domain to
`127.0.0.1:<port>` and install with `--url https://bragnan.example.org --tls none`.

## What it writes

Everything is in one directory: `/opt/bragnan` as root, `~/bragnan` otherwise (`--dir`).

| Path | Mode | Content |
|---|---|---|
| `.` | 700 | |
| `.env` | 600 | settings, with random database passwords (never printed) |
| `compose.yml`, `Caddyfile`, `initdb/` | 644 | from the release |
| `secrets/master.key` | 600, user 10001 | the vault master key: 32 random bytes |
| `secrets/` | 711 | the server reads files here by name and cannot list them |
| `backups/` | 700 | backups and their checksums |
| `install.sh` | 700 | a copy of the installer, for the commands below |

At the end it creates the first administrator, or prints a one-time link to create them in the
browser. That link is the only secret it shows. It works once and expires;
`./install.sh setup-link` makes a new one. It refuses once the instance is set up. Without a
terminal, `--admin-email` and `--admin-password-file` (the password on the file's first line)
create the account; a password the policy refuses is reported, and the link is printed instead.
`bragnan admin create` does the same from the server's console:
`docker compose exec api bragnan admin create --email you@example.org --name "Your name"`. The first word of the
name is their first name and the rest their last name; for a first name of several words, give `--first-name` and
`--last-name` instead.

**Keep a copy of `secrets/master.key` somewhere else.** Every password and key people store in
Bragnan is encrypted with it. Encrypted backups include it; plain backups do not.

Without `--url` or `--domain`, the address is `http://127.0.0.1:<port>`: fine to try Bragnan on
this machine, but sign-in cookies are not marked secure over plain http. Use https for anything
else.

## Running it again

`install` can run any number of times. It keeps `.env` and the master key, generates only what is
missing, applies options you pass again (a new `--url`, `--http-port`, `--domain`), and starts
whatever is not running. A deployment file that changed is replaced, and the previous one is kept
beside it as `<file>.before-<time>`. Other settings from
[`.env.example`](../../.env.example) go in `.env` by hand; run `./install.sh install` to apply
them.

## Commands

Run them from the install directory (`cd /opt/bragnan`) or give `--dir`.

| Command | What it does |
|---|---|
| `./install.sh check` | the checks above; changes nothing |
| `./install.sh install` | install, or apply the settings again |
| `./install.sh update` | back up, then move to another release (see below) |
| `./install.sh backup` | back up now |
| `./install.sh restore FILE` | restore a backup; `--with-version` also puts back the version that made it |
| `./install.sh status` | containers, health checks and `bragnan doctor` |
| `./install.sh setup-link` | a new one-time setup link |
| `./install.sh main-domain NAME` | make `https://NAME` the address of Bragnan, and Caddy's domain ([Domains](domains.md)) |
| `./install.sh way-in tailscale` | let your devices in without opening a port, or anyone with `--public`; `way-in cloudflare --domain NAME` does it with a Cloudflare tunnel, `way-in off` goes back, `way-in` alone says what is on ([A way in](way-in.md)) |
| `./install.sh terminal on` | let administrators open a terminal of this server in Bragnan, with a code of an authenticator app; `terminal off` forgets it ([Terminal of the server](server-terminal.md)) |
| `./install.sh uninstall` | remove the containers; the data stays |
| `./install.sh host --sandbox` | when Bragnan runs from a [platform template](platforms.md#the-code-sandbox) instead: install gVisor on this server and print the values to set on the platform; nothing else |
| `./install.sh machine` | on **another** server: install the sandbox alone, so that it runs programs and browsers for this Bragnan, and print the code to paste ([Other machines](sandbox-machines.md)); `machine remove` stops it |

`--dry-run` shows what install, update, restore, main-domain, way-in or uninstall would change without changing it.
Questions are asked on the terminal; without one, `--yes` is needed and answers yes, except to
installing software: that takes `--install-deps`.

## Updating

Download the new release's `install.sh` (checked as above) and run `./install.sh update`, or
`./install.sh update --version <version>` with a downloaded bundle. It takes a backup, replaces the
deployment files (keeping the old ones beside them), sets `BRAGNAN_VERSION`, pulls the images and
restarts. The API applies database migrations when it starts. [Updates](updates.md) explains how
to go back.

## Backups

`./install.sh backup` writes `backups/bragnan-<time>.tar.age` (or `.tar`) and its `.sha256`:

- the database (`pg_dump`, consistent while Bragnan runs);
- the files in local storage (the `objects` volume);
- the vault master key, only in encrypted backups.

Encryption uses [age](https://age-encryption.org). Give your public key once:
`./install.sh backup --age-recipient age1…` (it is saved in `.env` as `BACKUP_AGE_RECIPIENT`; a
file of recipients works too). Keep the matching identity away from the machine: whoever has it
and a backup has everything. Without a recipient, backups are plain, leave the master key out,
and say so.

Retention: the newest 7 are kept (`BACKUP_KEEP`, or `--keep`). Two more limits can be added: an age
in days (`BACKUP_KEEP_DAYS`, or `--keep-days`) and a total size in GB (`BACKUP_KEEP_GB`, or
`--keep-gb`); `0` is no limit, and the last backup always stays. The ones beyond a limit are listed, and
removed only with `--prune`. With the [manager](manager.md), all three are in **Administration →
Server**. Run it on a schedule, for example in root's crontab:

```text
15 3 * * * /opt/bragnan/install.sh backup --yes --prune >> /var/log/bragnan-backup.log 2>&1
```

Then copy `backups/` off the machine (rsync, restic, your provider's snapshots): a backup on the
same disk does not survive the disk.

What a backup does **not** hold: files kept in S3-compatible storage (use the provider's versioning,
see [Files](files.md)); the voice models, the [models that run on the server](local-models.md)
and the sandbox images, which are downloaded again; Caddy's
certificates, which are issued again; anything outside Bragnan: the mail accounts, calendars and
services people connect, other applications on this machine, and the apps people install from
registries beyond what Bragnan stores about them.

## Restoring

```sh
./install.sh restore backups/bragnan-20270110T031500Z.tar.age --identity ~/bragnan-backup.key
```

It checks the `.sha256`, decrypts, shows the date and version of the backup, and asks you to type
`restore`. Then it:

1. takes a backup of the current state (unless `--no-backup`);
2. stops the API, the worker and the web app;
3. restores into a new database and, only when that succeeded, swaps it in. The current database
   is renamed `bragnan_before_restore_<time>`, not deleted;
4. copies the current files to a volume of their own (`<project>_objects-before-restore-<time>`),
   then puts the backup's in place;
5. puts the backup's master key in place, keeping the current one as
   `secrets/master.key.before-restore-<time>` if they differ;
6. starts everything and waits for the health checks.

A copy saved by [the app for computers](../guide/desktop.md#install-bragnan-itself-on-this-computer) holds a backup and the key of its vault. On a new
installation of the same version, put both in place, then restore the backup it holds:

```sh
sudo tar -C /opt/bragnan -xpf bragnan-copy-2027-01-10.tar
sudo sh -c 'cd /opt/bragnan && ./install.sh restore "$(ls -t backups/bragnan-*.tar | head -n 1)"'
```

If the restore fails, the current database is left as it was and Bragnan starts again. If Bragnan does not
start with the backup, the database, the files and the master key of before come back by themselves. A
backup made by a newer version is refused before anything changes: update Bragnan first. One made by an earlier version is
adapted to the one that runs; to go back to that version instead, see [Going back](updates.md#going-back).

Once you are satisfied, remove what was kept aside with the commands it prints, or restore with `--tidy`,
which removes it once Bragnan has started; what was there is then in the backup taken at step 1. With an encrypted
backup at step 1, or `--no-backup`, `--tidy` keeps it. A plain backup has no
master key: the current one must be the one the backup was made with.

With the [manager](manager.md), **Administration → Server** lists the backups and restores a plain one with a
click. An encrypted one is restored from here, because its key is not on the server.

One person can also go back alone, without the others: see [Your backups](../guide/backups.md).

To move to another machine: install there with the same version, copy the backup and the age
identity, and restore.

## Removing

`./install.sh uninstall` stops and removes the containers. The volumes, the directory and the
backups stay, and it prints the commands that would delete them; it never runs them. Running
`./install.sh install` again brings the same instance back.

## Testing the installer

[`scripts/test-install-units.sh`](../../scripts/test-install-units.sh) (`make test-install-units`) takes
a few seconds: it checks what the installer says and does when gVisor cannot be downloaded, when the
domain does not point to the server, and when it is piped from curl, in throwaway containers with
stand-ins for Docker, apt, curl and the DNS.

[`scripts/test-install.sh`](../../scripts/test-install.sh) runs the whole cycle on the local Docker with the images of
`make docker-build`: a piped copy that is not from a release (refused), dry run, install, install
again, first administrator from the installer (a weak password refused), encrypted and plain
backups, restore, update, status, uninstall and install on the kept data. It uses a temporary
directory and a project name of its own, and removes them at the end. CI runs it on every change.
