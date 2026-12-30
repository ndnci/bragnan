# Podman instead of Docker

Bragnan runs on Podman as it does on Docker: the same images, the same updates and backups, the same sandbox under gVisor. Podman comes
from your system's own packages, and has no service that runs all the time.

## Before you start

- **Podman 4.9 or newer**: Debian 13, Ubuntu 24.04, or a newer version of either.
- **As root.** Bragnan uses the system's Podman. Without root, gVisor cannot limit the memory of the programs Bragnan runs.
- **systemd**, which starts Bragnan again with the machine.

## Install

```sh
curl -fsSL @INSTALL_URL@ | sudo bash -s -- install --engine podman
```

Without `--engine`, the installer takes Podman by itself when it is there and Docker is not. When neither is there, it asks.

It installs what is missing after asking: Podman, Docker Compose (a program of its own, which Podman runs) and gVisor. Everything else is as in
[Installing](install.md).

## What is different

| | With Podman |
|---|---|
| Commands | `podman` where this documentation says `docker`: `cd /opt/bragnan && sudo podman compose logs`. |
| With the machine | `bragnan-containers.service` starts Bragnan again. Podman does not do it by itself. |
| A part that keeps failing | Podman starts it again at once, 50 times at most, then leaves it off. Find out why with `podman compose logs`, then run `sudo ./install.sh restart`. |
| The sandbox | It has a Podman service of its own, `bragnan-sandbox-engine`, whose containers all run under gVisor. |
| Models on this server | They run on the processor, not on an NVIDIA card. |
| Coolify, Dokploy | They need Docker. |

## Why the sandbox has its own service

Podman ignores the runtime a container asks for at its socket: it uses the usual one and says nothing. The programs of the assistant would then
run without gVisor, on your server's own kernel. The service `bragnan-sandbox-engine` was started with gVisor, so everything it makes
runs under it. Bragnan also checks each container before it starts, and turns the sandbox off if one is not under gVisor.

It sleeps until a program is needed. To look at it:

```sh
systemctl status bragnan-sandbox-engine.socket
sudo podman --url unix:///run/bragnan/sandbox-engine.sock info --format '{{.Host.OCIRuntime.Name}}'   # runsc
```

By hand, without the installer, this is what the sandbox needs in `.env`, once that service is there:

```bash
BRAGNAN_DOCKER_SOCKET=/run/podman/podman.sock
BRAGNAN_DOCKER_GID=0
BRAGNAN_SANDBOX_ENGINE_SOCKET=/run/bragnan/sandbox-engine.sock
```

## From Docker to Podman

The data is in the volumes of the engine that made them, so an install keeps its engine. To change:

1. Make a backup: `sudo /opt/bragnan/install.sh backup`.
2. Stop the first one: `sudo /opt/bragnan/install.sh uninstall`. Its data stays.
3. Install in another folder with `--dir /opt/bragnan-podman --engine podman`, then restore the backup there with its own `install.sh restore`.

Design: ADR-0261.
