# Coolify, Dokploy and OpenShip

Templates for three self-hosting platforms run the same four services as the
[Compose file](docker-compose.md): PostgreSQL with pgvector, the API, the worker and the web app.
The platform puts its proxy and certificate in front of the web app.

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

- **The database and the vault key are prepared by the PostgreSQL service.** Before PostgreSQL
  starts, its entrypoint writes the vault master key into the `secrets` volume (owned by the
  server's user, mode 600). On first start only, it also creates the Bragnan roles and
  extensions. The API and the worker mount that volume read-only.
- **Where the vault key comes from.** Coolify and Dokploy generate it (32 random bytes, base64)
  and show it among the service's environment variables. That value is the copy you keep. It is
  used on the first start only; changing it later changes nothing, because the key in the volume
  wins. OpenShip cannot generate a key in that format, so the key is generated in the volume on
  first start; copy it from there (`cat /run/secrets/bragnan/master.key` in the API's terminal)
  and keep it safe.
- **One network.** The platforms give each deployment a network of its own and connect their
  proxy to it. The installer keeps the database on a network without a route out; here the
  database is reachable from the platform's proxy network, though never published.
- **No sandbox, no voice service.** These need the container engine or extra images; use the
  [installer](install.md) for them.
- **Settings.** Outgoing email is set in the app (Administration → Outgoing email). Single sign-on
  (`BRAGNAN_OIDC_*`), and mail too (`BRAGNAN_SMTP_*`), can be set in the platform's environment
  editor. Other settings of [`.env.example`](../../.env.example) need a
  line in the template's service environment.
- **On OpenShip**, the read-only file systems, dropped capabilities and memory limits of the other
  templates cannot be expressed in the catalogue format, so the containers run without them.

## Coolify

1. In a project, **New resource → Docker Compose Empty**, paste the file below, save.
2. Coolify generates the passwords and the vault key (`SERVICE_PASSWORD_*`,
   `SERVICE_REALBASE64_32_MASTERKEY`). Copy the key somewhere safe.
3. Set the domain of the **web** service (an https address) and deploy.
4. Open the API's logs and find the line ending with `/setup#token=…`: that one-time link creates
   the first administrator. A new link: run `bragnan admin bootstrap-token` in the API's terminal.

<!-- release-file deploy/platforms/coolify/bragnan.yaml bragnan-coolify-<version>.yaml -->

[Download](@RELEASE_DOWNLOAD@/bragnan-coolify-<version>.yaml) ·
[Source on GitHub](@RELEASE_SOURCE@/deploy/platforms/coolify/bragnan.yaml)

## Dokploy

1. Create a **Compose** service. Under **Advanced → Import**, paste the base64 below: it holds
   the Compose file and the template, as the Dokploy templates catalogue encodes them. Or paste
   `docker-compose.yml` as the Compose file and set the environment from `template.toml` by hand.
2. Dokploy fills `${domain}`, `${password:32}` and `${base64:32}`. Copy `BRAGNAN_MASTER_KEY`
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
needs OpenShip 0.9.2 or newer, for `entrypointArgv`. Then open the setup link from the API's logs.

<!-- release-file deploy/platforms/openship/bragnan.json bragnan-openship-<version>.json -->

[Download](@RELEASE_DOWNLOAD@/bragnan-openship-<version>.json) ·
[Source on GitHub](@RELEASE_SOURCE@/deploy/platforms/openship/bragnan.json)

## Backups

Back up three volumes: the database, the files and the secrets. Or back up the database with your
platform's PostgreSQL backups (database `bragnan`) and the files volume with its volume backups. A
backup without the vault key cannot decrypt what people stored in the vault. What a backup does
not hold is the same as with the [installer](install.md#backups).

## Testing

[`scripts/test-platform-templates.py`](../../scripts/test-platform-templates.py) (`make test-templates`, in CI) deploys each template on the
local Docker with the images of `make docker-build`. It does what the platform documents it does:

- for Coolify, it fills the magic variables;
- for Dokploy, it evaluates `template.toml` and checks `meta.json` as the templates repository's
  validator does;
- for OpenShip, it validates the file against the published schema and turns it into services.

Then it waits for the health checks, creates the first administrator through the setup link,
restarts the database and the server, signs in again and checks the vault key did not change.

## External validation: not done

None of the three has been submitted or run on the platform itself:

- **Coolify** does not accept new service templates for now (contributions are paused), and asks
  that the project have 1,000 stars on GitHub. Pasting the file into **Docker Compose Empty** is
  the supported way.
- **Dokploy** reviews templates as pull requests to the templates repository, with a preview that
  the author must have tested.
- **OpenShip** reviews catalogue apps as pull requests and lists them only when `available` is
  true; it is false here until the template has run on OpenShip.

The tests above show the templates are valid Compose (and, for OpenShip, valid against the
published schema) and that the stack they describe works. They do not show that each platform
interprets them in exactly that way.
