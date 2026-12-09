# Code sandbox

With the sandbox set up, the assistant can run short Python, Node.js and Bash programs to
calculate, convert or analyse data and to check code (the **Run code** tool). Every run gets a
fresh container without network, with only the data the assistant passes it, removed once the
run ends. Design: ADR-0025.

The sandbox is optional. Without it, the assistant simply has no tool to run code.

## How it fits together

- `bragnan-sandbox`, the **controller**, ships in the server image. It is the only Bragnan
  process that talks to the container engine, through its socket. Never give that socket to the
  API or the worker.
- The **worker** and the **API** call the controller over HTTP with a shared token.
- Programs run in the **runtime image** (`bragnan-sandbox-runtime`): Python 3, Node.js, Bash and
  the core utilities.

## Install gVisor (strongly recommended)

A plain container shares the host's kernel. gVisor (`runsc`) adds a kernel of its own between the
program and the host, which is what makes running untrusted code reasonable. The controller uses
it automatically when the engine has it.

On Debian or Ubuntu (see gvisor.dev for other systems):

```sh
curl -fsSL https://gvisor.dev/archive.key | sudo gpg --dearmor -o /usr/share/keyrings/gvisor-archive-keyring.gpg
echo "deb [arch=$(dpkg --print-architecture) signed-by=/usr/share/keyrings/gvisor-archive-keyring.gpg] https://storage.googleapis.com/gvisor/releases release main" \
  | sudo tee /etc/apt/sources.list.d/gvisor.list
sudo apt-get update && sudo apt-get install -y runsc
sudo runsc install          # registers the runsc runtime with Docker
sudo systemctl reload docker
docker run --rm --runtime=runsc hello-world   # check
```

Without gVisor the controller starts anyway, logs a warning, and the health center shows the
**Code sandbox** check as a warning. Set `BRAGNAN_SANDBOX_RUNTIME=runsc` to refuse to run
without it.

## Turn it on with Docker Compose

1. Create the shared token (at least 32 characters), readable by the server image's user:

   ```sh
   openssl rand -hex 32 > secrets/sandbox.token
   sudo chown 10001:10001 secrets/sandbox.token && chmod 600 secrets/sandbox.token
   ```

2. In `.env`:

   ```
   COMPOSE_PROFILES=sandbox            # add to the profiles you already use, comma-separated
   BRAGNAN_SANDBOX_URL=http://sandbox:8095
   BRAGNAN_SANDBOX_TOKEN_FILE=/run/secrets/bragnan/sandbox.token
   BRAGNAN_DOCKER_GID=999              # stat -c %g /var/run/docker.sock
   ```

3. `docker compose up -d`. The controller pulls the runtime image on first start.
4. **Health** (administrators) shows **Code sandbox**: OK with gVisor, a warning otherwise.

The `sandbox` service is on the internal network only, reachable by the API and the worker. It
mounts the engine socket with the socket's group, not as root, and is otherwise as locked down as
the other services.

## Settings

The worker and the API:

| Variable | Default | Meaning |
|---|---|---|
| `BRAGNAN_SANDBOX_URL` | — | The controller's base URL. Empty: no sandbox. |
| `BRAGNAN_SANDBOX_TOKEN` / `_FILE` | — | The shared token, at least 32 characters. |

The controller (`bragnan-sandbox`):

| Variable | Default | Meaning |
|---|---|---|
| `BRAGNAN_SANDBOX_TOKEN` / `_FILE` | — | The same token. |
| `BRAGNAN_SANDBOX_IMAGE` | — (compose: the published runtime image) | Image programs run in. |
| `BRAGNAN_SANDBOX_BIND` | `127.0.0.1:8095` | Address it listens on (compose: `0.0.0.0:8095`). |
| `BRAGNAN_SANDBOX_DOCKER_SOCKET` | `/var/run/docker.sock` | The engine socket. |
| `BRAGNAN_SANDBOX_RUNTIME` | `auto` | `auto` (gVisor when available), `runsc` (required) or `runc`. |
| `BRAGNAN_SANDBOX_MEMORY_MB` | `512` | Memory per run, no swap. |
| `BRAGNAN_SANDBOX_CPUS` | `1` | CPUs per run. |
| `BRAGNAN_SANDBOX_PIDS` | `128` | Processes and threads per run. |
| `BRAGNAN_SANDBOX_WORK_MB` | `256` | Size of the run's working directory. |
| `BRAGNAN_SANDBOX_MAX_RUNS` | `2` | Runs at the same time; others wait up to 30 seconds. |

Fixed limits: 200,000 characters of code, 20 input files (8 MiB in all), a time limit of 1 to 300
seconds (30 by default), 64 KiB of each output stream, 20 output files of at most 2 MiB (8 MiB in
all).

## Libraries

The runtime image has only the Python and Node.js standard libraries. To offer more, build your
own image from it and point the controller at it:

```dockerfile
FROM ghcr.io/OWNER/bragnan-sandbox-runtime:latest
USER root
RUN apt-get update && apt-get install -y --no-install-recommends python3-pandas python3-matplotlib \
    && rm -rf /var/lib/apt/lists/*
USER 65534:65534
```

Keep the entry point (`/usr/local/bin/bragnan-run`) and the `nobody` user. Programs have no
network, so they cannot install anything themselves.

## Troubleshooting

- **"The sandbox controller does not answer"**: `docker compose logs sandbox`. A wrong
  `BRAGNAN_DOCKER_GID` shows as a permission error on the socket.
- **Runs fail with "busy"**: raise `BRAGNAN_SANDBOX_MAX_RUNS` if the host has room.
- **"killed" results**: the program used more than `BRAGNAN_SANDBOX_MEMORY_MB`.
- The controller removes its containers after every run and any leftovers (label
  `bragnan.sandbox=run`) when it starts.

## Outside Docker Compose

Run `bragnan-sandbox` on a host with Docker as a user in the `docker` group, with the variables
above, and bind it to an address only the worker and the API reach. `bragnan-sandbox check`
exits with 0 when it is healthy.
