# ADR-0262: An install without containers

- Status: accepted
- Date: 2026-12-30
- Completes: ADR-0063 (the manager), ADR-0261 (Podman)
- Uses: ADR-0036 (the all-in-one image), ADR-0044 (gVisor is required), ADR-0127 (Bragnan never exhausts its server)

## Context

Some people do not want Docker, nor anything like it: on Proxmox they give each program a small machine of its own (LXC), and a container
inside a container is one layer too many. Others have a server where containers are not allowed.

Bragnan is a database, three programs and a web app. None of them needs a container. What does need one is what the assistant runs: a program it
wrote, or a browser on a page nobody checked.

## Decision

- **`--engine none`**: the database, the server, the worker, the web app and the manager are services of systemd. Nothing else changes: the same
  `.env`, the same `compose.yml`, the same commands of the installer, the same backups, which go from one kind of install to the other.
- **A version is one folder with everything it needs**, its own C library and PostgreSQL 17 included. It is taken out of the all-in-one image
  already built, so nothing is compiled a second time and the programs are the same bytes. The distribution's packages are not used: Ubuntu 24.04
  has PostgreSQL 16, and a backup of one would not go into the other.
- **`compose.yml` stays the only description of the services.** Compose renders it without any container engine, and the manager
  (`crates/manager/src/native.rs`) makes a unit of each service. A setting added there is not written a second time. A test refuses a service
  of `compose.yml` that nobody said how to run.
- **Each service sees its version's folder as the whole disk** (`RootDirectory=`), read-only, with its own data and nothing of the machine. It has an
  account of its own, no privilege, no device, and the memory limit of `compose.yml`.
- **The services answer on addresses of the machine that nothing outside reaches** (`127.83.…`), under the names of `compose.yml`. Only the web app
  listens where the person chose.
- **An update is a folder beside the one that runs.** It is downloaded and checked before anything stops, and its checksum is in the signed list
  of versions. When the new version does not start, the settings and the database go back, and the folder before is still there.
- **What needs isolation stays in containers, on Podman**, as in ADR-0261: the sandbox under gVisor, the browser, the voice, the search. Without
  Podman, Bragnan runs and these parts are off, with the reason.
- **The search engine and the ways in have the machine's network**, because a container does not reach the machine's own addresses. The search
  engine answers at its own address alone. For a search that leaves by a person's way out (ADR-0137), the worker listens at its own address
  instead of all of them.

## Consequences

- Linux with systemd 247 or newer, as root, on x86_64 or arm64.
- A version takes 1.2 GB on the disk, and 3 GB have to be free for an update.
- The manager runs on the machine itself, as root, because it adds services. It still does only what its closed list of actions says, and starts
  nothing but the installer.
- The accounts `bragnan`, `bragnan-db` and `bragnan-web` are shared by the installs of a machine. Two installs there are as separate as two
  folders of the same account, less than with containers.
- CI makes the folder from the images it built and runs the installer's whole test with it.

## Considered

- **Packages for each distribution** (`.deb`, `.rpm`): a build, a repository and a signature for each, with another PostgreSQL in each.
- **One program that holds everything**: PostgreSQL and the web app are programs of their own; it would unpack the same folder.
- **Units written by hand** in the repository: a second description of the services, which would drift from `compose.yml`.
- **systemd's own isolation for the assistant's programs**: they would share the machine's kernel. Bragnan requires gVisor for them (ADR-0044).
