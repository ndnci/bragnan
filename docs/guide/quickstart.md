# Quickstart

<a href="../demo/" target="_blank">Try the demo</a> first, in your browser: the real interface with
fictional data, nothing to install. What you change there is gone when you leave.

## 1. Install it

Where do you want to install it? Each page has its commands, and what you need before you start.

<!-- tabs -->

- [Server or VPS](../operations/install.md)
- [Windows](../operations/install-windows.md)
- [Mac](../operations/install-mac.md)
- [Linux](../operations/install-linux.md)
- [Coolify, Dokploy…](../operations/platforms.md)
- [Docker or Podman](../operations/all-in-one.md)

<!-- /tabs -->

| | Choose it when | What you do |
|---|---|---|
| [Server or VPS](../operations/install.md) | you want it at any hour, from your phone and your computers, at an address of yours | one command, which asks the rest |
| [Windows](../operations/install-windows.md), [Mac](../operations/install-mac.md) or [Linux computer](../operations/install-linux.md) | you have no server and do not want to rent one; it answers while the computer is on | press **Install** in [the app for computers](desktop.md#install-bragnan-itself-on-this-computer) |
| [Coolify, Dokploy or OpenShip](../operations/platforms.md) | one of them already runs your services | paste a template |
| [One container](../operations/all-in-one.md) | you already use Docker or Podman, and want to try it or have a proxy of your own; without programs, browser and voice | two commands |

Not sure? Start on your own computer: a backup taken there is restored on a server, so you can move later with everything you have.

## 2. Take the first steps

Make your account, add a model and ask your first question: [First steps](first-steps.md).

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
