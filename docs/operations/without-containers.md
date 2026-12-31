# Without containers

Bragnan can run without Docker and without any container: the database, the server and the web app are then services of your machine, started by
systemd. Updates, backups and settings work as everywhere else, from the app or from the server.

## Before you start

- **Linux with systemd 247 or newer**: Debian 11, Ubuntu 22.04, or a newer version of either. On x86_64 or arm64.
- **As root**, because the installer adds services to the machine.
- **3 GB free on the disk**, plus your files. PostgreSQL is included: Bragnan does not use the one of your system.

## Install

```sh
curl -fsSL @INSTALL_URL@ | sudo bash -s -- install --engine none
```

It downloads one folder of about 400 MB with everything Bragnan needs. The rest is as in [Installing](install.md).

## The sandbox and the browser

The programs your assistant writes, and the browser it uses, have to be kept apart from your machine. These parts run in containers, with
[Podman](podman.md), under gVisor. The installer offers to install it. Bragnan uses Podman 4.9 or newer, which Debian 13 and Ubuntu 24.04 have.

If you say no, Bragnan works and these parts stay off. The voice on this server, SearXNG, Signal and the HTTPS certificate made by Bragnan (Caddy)
need Podman as well. To add one later:

```sh
sudo /opt/bragnan/install.sh component add sandbox --install-deps
```

Without Podman, the sandbox can also be [on another machine](sandbox-machines.md).

## In a Proxmox container (LXC)

1. Create an unprivileged container with Debian 13, 4 GB of memory and 20 GB of disk.
2. In its **Options**, **Features**, turn on **nesting**. systemd needs it to give each service a folder of its own.
3. Start it, open its console and run the command above.

This was not tried on Proxmox itself. gVisor may not start there: the installer tries it, and leaves the sandbox off with the reason when it does not.

## What is where

| | |
|---|---|
| The settings | `/opt/bragnan/.env` |
| The database | `/opt/bragnan/data/pgdata` |
| Your files | `/opt/bragnan/data/objects` |
| The version that runs | `/opt/bragnan/versions/` |
| The services | `bragnan-postgres`, `bragnan-api`, `bragnan-worker`, `bragnan-web`, `bragnan-manager` |

```sh
sudo systemctl status 'bragnan-*'           # what runs
sudo journalctl -u bragnan-api -n 100       # what the server said
sudo /opt/bragnan/install.sh restart        # start everything again
```

The services answer on addresses that begin with `127.83`, which nothing outside of the machine reaches. A program that listens on every address at
port 5432, 8080 or 8097 is in their way: the installer says which port.

Do not change the services' files: they are written again from `.env` at each update.

## From Docker to this, and back

A backup goes from one kind of install to the other.

1. Make a backup: `sudo /opt/bragnan/install.sh backup`.
2. Stop the first one: `sudo /opt/bragnan/install.sh uninstall`. Its data stays.
3. Install in another folder with `--dir /opt/bragnan-2 --engine none`, then restore the backup there with its own `install.sh restore`.

Design: ADR-0262.
