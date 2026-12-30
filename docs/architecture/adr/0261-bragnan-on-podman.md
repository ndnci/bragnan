# ADR-0261: Bragnan on Podman

- Status: accepted
- Date: 2026-12-30
- Completes: ADR-0025 (the code sandbox), ADR-0044 (gVisor is required), ADR-0063 (the manager)
- Uses: ADR-0127 (Bragnan never exhausts its server)

## Context

People asked for Bragnan without Docker: Fedora, Red Hat and Debian come with Podman, which needs no service that runs all the time.
Podman answers Docker's requests at its own socket, so the images and `compose.yml` could be the same.

It was tried before anything was written, with Podman 5.4 on Debian 13. Most of it works. What does not, does so in silence:

- **Podman ignores the runtime a container asks for** at its socket, Docker's way or its own. A container that asks for gVisor gets
  the usual one, and the answer is "created". Bragnan would have said "isolated by gVisor" while programs ran on the server's kernel.
- It lists `runsc` among its runtimes whether it is installed or not.
- It does not know the option that leaves the host without an address on a program's network. Programs would have reached every
  service of the server that listens on all addresses.
- It does not read the health check written in an image, does not start `unless-stopped` containers again with the machine, and refuses
  image names without a registry on its command line.
- It starts a container that fails again at once and without end: 4,859 times in 33 minutes for a server that could not read its
  database, while the installer waited for it. Docker waits longer after each failure.

## Decision

- **The system's Podman, run by root**, from 4.9 on. Without root, gVisor cannot limit the memory of a program.
- **The assistant's programs have a Podman service of their own**, `bragnan-sandbox-engine`, started with `--runtime runsc`: whatever
  asks it for a container gets gVisor. It is a systemd socket, and nothing runs while no program is needed.
- **The controller checks every container before it starts it**: when gVisor was asked and Podman gave something else, the container is
  removed and the sandbox turns itself off, with the reason in Health. It never trusts the list of runtimes.
- **The network of a program is made Podman's own way**, internal and without names, where the host has no address.
- **What images say of their health is also in `compose.yml`**, for both engines. A test compares them.
- **The installer starts Bragnan again with the machine** through a systemd service, and installs Compose, a program of its own that
  Podman runs, checked against its checksum.
- **A container that fails is started again 50 times, not without end** (`BRAGNAN_RESTART`, ADR-0127): then it stays off, and an update or
  a restore that does not work goes back by itself. Starting it by hand, or the machine, begins the count again. The programs wait for
  the database by themselves, so a slow start of the machine does not use them up.
- **Docker stays the default.** Podman is taken when it is here and Docker is not, or with `--engine podman`. The engine of an install
  does not change afterwards: its data is in the volumes of that engine. A backup restored elsewhere moves it.

## Consequences

- One `compose.yml`, the same images, the same updates and backups, from the app or from the server.
- Models on an NVIDIA card are not offered under Podman, which reaches cards in another way. They run on the processor.
- Coolify and Dokploy need Docker.

## Considered

- **Podman without root**: gVisor cannot limit memory there, and one program could take all of the server's.
- **`podman-compose`**: another program with its own reading of `compose.yml`, and two behaviours to test.
- **Making runsc the default of the whole system** in `containers.conf`: it would change everything else that runs on that server.
