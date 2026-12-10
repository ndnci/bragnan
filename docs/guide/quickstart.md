# Quickstart

## On a server

You need Linux with Docker and the Compose plugin (2.20 or newer), 2 GB of memory and 10 GB of
disk. Download the installer of a release, check it, read it, and run it:

```sh
v=<version>
base=https://github.com/<owner>/bragnan/releases/download/v$v
curl -fsSLO "$base/install.sh" -fsSLO "$base/SHA256SUMS"
sha256sum --check --ignore-missing SHA256SUMS
less install.sh
chmod +x install.sh
./install.sh install --domain bragnan.example.org
```

With `--domain`, Caddy gets a certificate for that name; it needs ports 80 and 443 and a DNS
record pointing at the server. Behind your own reverse proxy, use
`--url https://bragnan.example.org --tls none` and forward that address to the port the installer
prints. Without either, Bragnan answers on `http://127.0.0.1:3000`, which is fine to try it on
this machine.

The installer checks the machine first and changes nothing if something is missing. On a machine
that already runs other things, it installs beside them without touching them.
[Installing](../operations/install.md) covers every option, backups and updates.

At the end it prints a **one-time setup link**. Open it to create the first administrator, then
follow the [first steps](first-steps.md).

## On Coolify, Dokploy or OpenShip

Templates for these platforms are in [`deploy/platforms`](../../deploy/platforms): see
[Coolify, Dokploy, OpenShip](../operations/platforms.md).

## From a checkout, to develop

You need Docker with Compose, the Rust toolchain of `rust-toolchain.toml`, Node 24 and pnpm 10.

```sh
make setup   # checks prerequisites, writes .env with random secrets, installs JS dependencies
make dev     # PostgreSQL, then the API, the worker and the web app in watch mode
```

The API prints the setup link; the web app is on `http://localhost:3000`. `make seed-demo` adds a
clearly fictional demo account to look around; it is refused in production. See
[Contributing](../contributing.md).
