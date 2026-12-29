# Quickstart

<a href="../demo/" target="_blank">Try the demo</a> first, in your browser: the real interface with
fictional data, nothing to install. What you change there is gone when you leave.

## Try it in one command

With Docker (or Podman) on any machine, one container holds PostgreSQL, the API, the worker and
the web app, with everything in one volume:

```sh
docker run -d --name bragnan --restart unless-stopped -p 127.0.0.1:3000:3000 -v bragnan-data:/data ghcr.io/<owner>/bragnan
docker exec -it bragnan bragnan admin create --email you@example.org --name "Your name"
```

Open `http://localhost:3000` and sign in. [All in one container](../operations/all-in-one.md)
covers settings, backups and updates.

## On your own computer

Your PC can be the home of your Bragnan, with no server to rent: [the app for computers](desktop.md#install-bragnan-itself-on-this-computer) installs it without a
command. By hand, see [Windows](../operations/install-windows.md),
[Mac](../operations/install-mac.md) or [Linux](../operations/install-linux.md). It answers while the PC is on.

## On a server, with your domain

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

The installer asks for the domain name (empty: this machine only), checks the machine, and offers
to install Docker and Compose when they are missing. With a domain, Caddy gets a certificate for
it: it needs ports 80 and 443 and a DNS record pointing at the server, which it shows you how to
create when it is missing. If another web server
holds those ports, it offers to install behind it. On a machine that already runs other things,
it installs beside them without touching them.

It then creates the first administrator (or, if you prefer, prints a one-time link to do it in
the browser) and ends on the address to open. [Installing](../operations/install.md) covers how
to check the script before running it, every option, backups and updates. Then follow the
[first steps](first-steps.md).

| | One container | Installer |
|---|---|---|
| Needs | any container engine | Linux, Docker with Compose (offered) |
| HTTPS | your proxy or platform | Caddy, or your proxy |
| Code sandbox, browser, voice | no | yes |
| Services hardened one by one | no | yes |

## On Coolify, Dokploy or OpenShip

Templates for these platforms are in [`deploy/platforms`](../../deploy/platforms): see
[Coolify, Dokploy, OpenShip](../operations/platforms.md).

## From a checkout, to develop

You need Docker with Compose, the Rust toolchain of `rust-toolchain.toml`, Node 24 and pnpm 10.

```sh
make setup   # checks prerequisites, writes .env with random secrets, installs JS dependencies
make dev     # PostgreSQL, then the API, the worker and the web app in watch mode
```

`make dev` ends on a summary: the web app's address (`http://localhost:3000`) and, until the first
administrator exists, the one-time setup link. `make seed-demo` adds a
clearly fictional demo account to look around; it is refused in production. See
[Contributing](../contributing.md).
