# Coolify, Dokploy and OpenShip

<!-- tabs -->

- [Server or VPS](install.md)
- [Windows](install-windows.md)
- [Mac](install-mac.md)
- [Linux](install-linux.md)
- **Coolify, Dokploy…**
- [Docker or Podman](all-in-one.md)

<!-- /tabs -->

Templates for three self-hosting platforms run the same four services as the
[Compose file](docker-compose.md): PostgreSQL with pgvector, the API, the worker and the web app,
plus `init`, which prepares the database and the vault key once before the server starts. The
platform puts its proxy and certificate in front of the web app.

A template is only a list of containers, volumes and variables: there is no script in it to read
before you paste it. What a deployment needs before the server starts is `bragnan init`, a command
of the server image (ADR-0107).

Each release fills in its version, its images and its addresses, and attaches the result to the
release, listed in its signed `SHA256SUMS`. The files on this page are those of **v<version>**,
ready to copy; the sources with placeholders are in
[`deploy/platforms`](../../deploy/platforms).

| Platform | Release file | Format |
|---|---|---|
| [Coolify](https://coolify.io) | [`bragnan-coolify-<version>.yaml`](@RELEASE_DOWNLOAD@/bragnan-coolify-<version>.yaml) | a service template: Compose with Coolify's magic variables |
| [Dokploy](https://dokploy.com) | [`bragnan-dokploy-<version>.tar.gz`](@RELEASE_DOWNLOAD@/bragnan-dokploy-<version>.tar.gz) (`docker-compose.yml`, `template.toml`, `meta.json`, `bragnan.png`) | a blueprint of the Dokploy templates repository |
| [OpenShip](https://openship.io) | [`bragnan-openship-<version>.json`](@RELEASE_DOWNLOAD@/bragnan-openship-<version>.json) | an app of the OpenShip catalogue (`app.schema.json`) |

## The quickest way: one Docker image

Every platform here can run the [all-in-one image](all-in-one.md) as a plain image resource,
without a template:

| Setting    | Value                                                             |
| ---------- | ----------------------------------------------------------------- |
| Image      | `ghcr.io/<owner>/bragnan:<version>`                               |
| Port       | `3000`                                                            |
| Volume     | a persistent volume mounted on `/data`                            |
| Domain     | yours, with HTTPS, on port 3000                                   |
| Variable   | `BRAGNAN_PUBLIC_URL` = that https address                         |

- **Coolify**: **New resource → Docker Image**.
- **Dokploy**: **Create Service → Application**, source **Docker**.
- **OpenShip**: a custom app with one service of that image, port and volume (the template below shows the format).

After the first deploy, open the service's terminal and run
`bragnan admin create --email you@example.org --name "Your name"`, or use the setup link in its
log. The templates below run one container per service instead, closer to the
[installer](install.md).

## What is different from the installer

The platforms do not run an install script and cannot place files on the server, so:

- **`init` prepares the database and the vault key.** Once PostgreSQL is healthy, the `init`
  service runs `bragnan init` and stops: it writes the vault master key into the `secrets` volume
  (owned by the server's user, mode 600) when it is not there yet, creates the Bragnan roles, the
  database and its extensions when they are missing, and sets the database password of Bragnan to
  the platform's value. Then the API starts. It runs again at each deployment and changes nothing
  that is in place. The API and the worker mount that volume read-only.
- **Where the vault key comes from.** Coolify and Dokploy generate it (32 random bytes, base64)
  and show it among the service's environment variables. That value is the copy you keep. It is
  used on the first start only; changing it later changes nothing, because the key in the volume
  wins (`init` says so in its log). OpenShip cannot generate a key in that format, so `init`
  generates it in the volume on first start; copy it from there
  (`cat /run/secrets/bragnan/master.key` in the API's terminal) and keep it safe.
- **Tokens.** The services that run beside the server (voice, models, sandbox) share a token with
  it, which the platform generates like the passwords.
- **One network.** The platforms give each deployment a network of its own and connect their
  proxy to it. The installer keeps the database on a network without a route out; here the
  database is reachable from the platform's proxy network, though never published.
- **The code sandbox** is an [optional service](#the-code-sandbox) on Coolify and Dokploy, once
  gVisor is installed on the server. OpenShip has none.
- **Settings.** Everything an administrator chooses is set in the app, in Administration
  ([Settings](settings.md)): mail, single sign-on, upload limits, updates. A setting of
  [`.env.example`](../../.env.example) that has no screen needs a line in the environment of the
  `api` and `worker` services.
- **On OpenShip**, the read-only file systems, dropped capabilities and memory limits of the other
  templates cannot be expressed in the catalogue format, so the containers run without them.

## Coolify

1. In a project, **New resource → Docker Compose Empty**, paste the file below, save.
2. Coolify generates the passwords, the tokens and the vault key (`SERVICE_PASSWORD_*`,
   `SERVICE_REALBASE64_32_MASTERKEY`). Copy the key somewhere safe.
3. Set the domain of the **web** service (an https address) and deploy. The **init** service runs
   first and stops once done: Coolify does not count it in the service's state.
4. Open the API's logs and find the line ending with `/setup#token=…`: that one-time link creates
   the first administrator. A new link: run `bragnan admin bootstrap-token` in the API's terminal.

<!-- release-file deploy/platforms/coolify/bragnan.yaml bragnan-coolify-<version>.yaml -->

[Download](@RELEASE_DOWNLOAD@/bragnan-coolify-<version>.yaml) ·
[Source on GitHub](@RELEASE_SOURCE@/deploy/platforms/coolify/bragnan.yaml)

## Dokploy

1. Create a **Compose** service. Under **Advanced → Import**, paste the base64 below: it holds
   the Compose file and the template, as the Dokploy templates catalogue encodes them. Or paste
   `docker-compose.yml` as the Compose file and set the environment from `template.toml` by hand.
2. Dokploy fills `${domain}`, `${password:N}` and `${base64:32}`. Copy `BRAGNAN_MASTER_KEY`
   somewhere safe.
3. In **Domains**, give the web service your domain with HTTPS on (Let's Encrypt), and make
   `BRAGNAN_PUBLIC_URL` match it. Bragnan refuses a plain-http address in production, so the
   generated `traefik.me` address is only a placeholder.
4. Deploy, then open the setup link from the API's logs as above.

<!-- dokploy-import deploy/platforms/dokploy/bragnan -->

::: code-group

<!-- release-file deploy/platforms/dokploy/bragnan/docker-compose.yml -->

<!-- release-file deploy/platforms/dokploy/bragnan/template.toml -->

<!-- release-file deploy/platforms/dokploy/bragnan/meta.json -->

:::

[Download the folder](@RELEASE_DOWNLOAD@/bragnan-dokploy-<version>.tar.gz) ·
[Source on GitHub](@RELEASE_SOURCE@/deploy/platforms/dokploy/bragnan)

## OpenShip

As a custom app of your organization: upload the file below from the dashboard (or
`POST /api/apps/custom`), install it, and choose the public route of the **web** endpoint. It
needs OpenShip 0.9.2 or newer. Then open the setup link from the API's logs.

OpenShip starts services in order but cannot wait for one to finish, so here `init` stays up once
its work is done (`bragnan init --stay`), and the API starts again until it is: a few restarts of
the API on the first deployment are expected.

<!-- release-file deploy/platforms/openship/bragnan.json bragnan-openship-<version>.json -->

[Download](@RELEASE_DOWNLOAD@/bragnan-openship-<version>.json) ·
[Source on GitHub](@RELEASE_SOURCE@/deploy/platforms/openship/bragnan.json)

## Updating

The Coolify and Dokploy templates take the version of every Bragnan image from one variable,
`BRAGNAN_VERSION`. Make a [backup](#backups) and read the release's notes first, then either let
Bragnan do it or do it yourself.

**By hand**

- **Coolify**: in the service's **Environment Variables**, set `BRAGNAN_VERSION` to the new
  version, save, and **Restart**.
- **Dokploy**: in the service's **Environment**, change the line `BRAGNAN_VERSION=…`, save, and
  **Deploy**.
- **OpenShip**: in each service whose image is `bragnan-server` or `bragnan-web`, change the
  version at the end of the image, then deploy the project.

**From Bragnan**

Once an administrator has [connected Bragnan to the platform](#connecting-bragnan-to-the-platform), Bragnan sets the version and deploys
through the platform's API. It only offers newer releases of the signed list, so
[update checks](updates.md#turning-update-checks-on) must be on: set
`BRAGNAN_UPDATE_MANIFEST_URL` and `BRAGNAN_UPDATE_PUBLIC_KEY` on the platform. Bragnan restarts
during the update and is away for a minute or two. Going back to an older version is done by hand.

### Deployed with a template that has a script in its database service

Templates before 0.6.0 prepared the database in a script of the `postgres` service. Pasting the
current file over such a template keeps everything (the volumes and the variables have the same
names, and `init` keeps the key that is in place), with three things to know:

1. Make a backup first.
2. Mail, single sign-on, upload limits and the update list are no longer passed from the platform's
   variables: if you had set them there, set them in **Administration** after the update (the
   variables can stay; nothing reads them).
3. **On Dokploy**, add the lines of the current `template.toml` that are missing from the
   service's **Environment**: `BRAGNAN_VOICE_TOKEN`, `BRAGNAN_LOCAL_MODELS_TOKEN` and
   `BRAGNAN_SANDBOX_TOKEN`, each 64 random letters and digits (`openssl rand -hex 32`). Coolify adds
   them by itself.

The volumes that held the voice and models tokens (`bragnan-voice-token`, `bragnan-models-token`)
are no longer used and can be deleted.

### Deployed with an older template

If your Compose file has the version written in it (`bragnan-server:0.2.0`), replace it once:

1. Make a backup.
2. Paste the current file of this page over the old one. Keep the names of the volumes and all the
   variables you have; your data stays in its volumes.
3. Add `BRAGNAN_VERSION` with the version you want and an empty `COMPOSE_PROFILES`. Coolify adds
   both by itself.
4. Deploy.

The [all-in-one image](#the-quickest-way-one-docker-image) has no such variable: change the tag of
the image on the platform.

## Connecting Bragnan to the platform

Bragnan asks for two things, only when it runs on one of these platforms: the address of the
dashboard and a token. Give the token as few rights as the platform allows. Bragnan encrypts it,
never shows it again, and uses it only to set `BRAGNAN_VERSION` and `COMPOSE_PROFILES` (on
OpenShip, the version of its own images), to deploy, and to read how the deployment goes.

**The address** is the one your browser shows when the dashboard is open. A public address must use
https. If the dashboard has no domain, use the server's private address: from a container, the
server is usually `http://172.17.0.1`, followed by the port of the dashboard (`:8000` for Coolify,
`:3000` for Dokploy). A firewall on the server can block that.

### Token for Coolify

1. In **Settings → Advanced**, turn on **API access** (an administrator of Coolify). If **Allowed
   IPs** is filled in, add the address Bragnan calls from.
2. In **Keys & Tokens → API Tokens**, choose the permissions **read**, **write** and **deploy**.
   Leave out `root` and `read:sensitive`: Bragnan does not need to see your secrets.
3. With Coolify 4.6.0 or newer, limit the token to the Bragnan service.
4. Choose an expiry, and note it: once expired, Bragnan says the token is not accepted.

Coolify tells its containers which service they are, so there is nothing else to fill in.

### Token for Dokploy

A Dokploy API key does everything its user can do, so make a user for Bragnan:

1. Invite a user with the role **member**. In its permissions, give access to the project, the
   environment and the service of Bragnan only, and turn on **Access to API/CLI**.
2. Sign in as that user and create an API key in its profile.

This needs Dokploy 0.29.0 or newer. Bragnan finds its service by the name Dokploy gave it. If it
cannot, copy the id from the address of the service's page (the last part, after `compose/`).

A key of an owner or an administrator works too, but whoever has it controls every service of the
platform. Dokploy's answers hold the whole environment of the service, its passwords included;
Bragnan sends it back with two lines changed and keeps none of it.

### Token for OpenShip

In **Settings → Access tokens**, create a token limited to the Bragnan project, with **read** and
**write**. Bragnan finds the project by its images; if the token sees several, copy the project's
id (`proj_…`).

## Optional services

On Coolify and Dokploy, the variable `COMPOSE_PROFILES` chooses extra services: `antivirus`,
`voice`, `models`, `sandbox`, or several with commas between them. Change it like the version, by
hand or from Bragnan (the sandbox only by hand, see below). The server uses the ones that are on
without another setting.

| Service | What it does | What it needs |
|---|---|---|
| `antivirus` | [ClamAV](files.md) checks every file added | about 1 GB of memory at rest, up to 3 GB while it reads new signatures, and a few minutes on the first start |
| `voice` | [speech](voice.md) on your server, with the models an administrator installs | about 75 MB of memory at rest, up to 2 GB while a large model works |
| `models` | [models that run on your server](local-models.md), chosen and downloaded by an administrator | 4 GB of memory for the small ones, much more for the capable ones, and the disk they take. Give it a limit with `BRAGNAN_LOCAL_MODELS_MEMORY` (`12g`) |
| `sandbox` | the [code sandbox](sandbox.md): the assistant runs the programs it writes, uses a browser, builds apps, gives each person a workshop | gVisor on the server and the group of the engine's socket, [below](#the-code-sandbox); about 1 GB of disk, more for the features turned on |

- **Turning one off on Dokploy** leaves its container running, unused, until you **Stop** and
  **Deploy** the service. Coolify removes it.
- **On OpenShip** this is not possible: its format has no services that can be off. Use the
  [installer](install.md) if you need them.
- With the installer, the voice service has no route to the internet. The platforms give a
  deployment one network, so here it has one.

### The code sandbox

Each program the assistant runs gets a container of its own, without network, under gVisor, which
gives it a kernel of its own. A template cannot install gVisor, so it is done once on the server,
as root, with the installer's `host` command (it installs gVisor and nothing else, and changes
nothing of the platform):

```sh
curl -fsSL @REPOSITORY@/releases/latest/download/install.sh | sudo bash -s -- host --sandbox
```

If gVisor cannot be downloaded, it says why; see [the code sandbox](sandbox.md#gvisor-required).

To read it first, download it as the [installer page](install.md) shows, then run
`sudo ./install.sh host --sandbox`.

It ends with the values to set in Bragnan's environment variables on the platform, for example:

```
COMPOSE_PROFILES=sandbox        (added to the others, with commas between them)
BRAGNAN_DOCKER_GID=988
```

`BRAGNAN_DOCKER_GID` is the group of the engine's socket (`stat -c %g /var/run/docker.sock`),
which differs from one server to another; if it is wrong, the `sandbox` service says which one to
set in its log. Deploy again, then **Administration → Health** shows **Code sandbox**, and
**Administration → Instance → Code sandbox** its features (internet access for programs, the
browser, apps in Rust, workshops), all off until an administrator turns them on.

- The `sandbox` service is the only one that gets the engine's socket, which is root on the
  server: it uses it only to start a locked-down container per run (ADR-0025).
- Where gVisor cannot run, `--no-gvisor` installs nothing and adds `BRAGNAN_SANDBOX_RUNTIME=runc`
  to the values: programs then share the server's kernel, and Health keeps a warning.
- Bragnan does not turn the sandbox on or off itself; changing the other services from Bragnan keeps
  it as it is.
- **Workshops** keep each person's files in a volume, `bragnan-workshop-<id>`, unused while the
  workshop is closed. Coolify and Dokploy can clean unused volumes: leave that option off, or the
  workshops are lost.
- The images of the sandbox follow `BRAGNAN_VERSION`; the browser, build and workshop images are
  downloaded only when an administrator turns their feature on.

## Backups

Back up three volumes: the database, the files and the secrets. Or back up the database with your
platform's PostgreSQL backups (database `bragnan`) and the files volume with its volume backups. A
backup without the vault key cannot decrypt what people stored in the vault. What a backup does
not hold is the same as with the [installer](install.md#backups).

## How the templates are made

The three files are written by [`scripts/platform-templates.py`](../../scripts/platform-templates.py)
from one description of the services; each platform differs only in how it gives the address and
the secrets, and in a few keys of its own. Change the description there and run the script; CI
fails when a template differs from what it writes (`--check`).

## Testing

[`scripts/test-platform-templates.py`](../../scripts/test-platform-templates.py) (`make test-templates`, in CI) first checks the templates are the ones the
script writes, then deploys each template on the
local Docker with the images of `make docker-build`. It does what the platform documents it does:

- for Coolify, it fills the magic variables;
- for Dokploy, it evaluates `template.toml` and checks `meta.json` as the templates repository's
  validator does;
- for OpenShip, it validates the file against the published schema and turns it into services.

For Coolify and Dokploy it also checks that every Bragnan image follows `BRAGNAN_VERSION`, that
`COMPOSE_PROFILES` starts the optional services, and that the sandbox alone gets the engine's socket,
in the group `BRAGNAN_DOCKER_GID` names, with the server's token. It refuses a template whose
services run a script.

Then it waits for the health checks and for `init` to finish, creates the first administrator
through the setup link, restarts the database and the server, signs in again and checks the vault
key did not change. Last, it deploys the Coolify template of the latest release, creates an
administrator, puts the current template over it as an update does, and checks the vault key and
the account are still there.

## External validation: not done

None of the three has been submitted or run on the platform itself:

- **Coolify** does not accept new service templates for now (contributions are paused), and asks
  that the project have 1,000 stars on GitHub. Pasting the file into **Docker Compose Empty** is
  the supported way.
- **Dokploy** reviews templates as pull requests to the templates repository, with a preview that
  the author must have tested.
- **OpenShip** reviews catalogue apps as pull requests and lists them only when `available` is
  true; it is false here until the template has run on OpenShip.

Updates and optional services through the platforms' APIs were written from their sources (Coolify
4.7.12, Dokploy 0.31.12, OpenShip 2.1.2) and tested against stand-ins, not on the platforms. If
something differs on yours, change the variable by hand and tell us.

The tests above show the templates are valid Compose (and, for OpenShip, valid against the
published schema) and that the stack they describe works. They do not show that each platform
interprets them in exactly that way.
