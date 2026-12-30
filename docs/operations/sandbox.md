# Code sandbox

With the sandbox set up, the assistant can run short Python, Node.js and Bash programs to
calculate, convert or analyse data and to check code (the **Run code** tool), and people can add
MCP servers that run as a program. Every run gets a
fresh container without network, with only the data the assistant passes it, removed once the
run ends. Design: ADR-0025.

The sandbox is optional. Without it, the assistant simply has no tool to run code. It can also run
[on other machines](sandbox-machines.md), to spare this server.

## How it fits together

- `bragnan-sandbox`, the **controller**, ships in the server image. It is the only Bragnan
  process that talks to the container engine, through its socket. Never give that socket to the
  API or the worker.
- The **worker** and the **API** call the controller over HTTP with a shared token.
- Programs run in the **runtime image** (`bragnan-sandbox-runtime`): Python 3, Node.js, Bash and
  the core utilities.

## gVisor (required)

A plain container shares the host's kernel. gVisor (`runsc`) adds a kernel of its own between the
program and the host, which is what makes running untrusted code reasonable. The controller
requires it (ADR-0044): without it, the sandbox stays off and Health says why.

**Never use the `runsc` package of Ubuntu or Debian.** It is years older than gvisor.dev's and starts nothing on
recent kernels. The installer replaces it. It also starts a real container with gVisor before it turns the sandbox
on, and at each update, instead of trusting Docker's list of runtimes.

**From the app**, Administration, Server, Optional parts shows the command to copy when gVisor is
missing; once it is there, the same screen installs and removes the sandbox.

**With the installer**, `install.sh install --sandbox` installs gVisor and turns the sandbox on
(a first install with a terminal asks). It uses gvisor.dev's Debian package where apt is, and its
release archive, checked against its SHA-512, elsewhere and when the package cannot be downloaded.

**"403 Forbidden" from storage.googleapis.com**: Google, which hosts gVisor, refuses the IPv6
addresses of some hosting companies. The installer then takes the archive over IPv4 by itself. The
system's updates do not renew a gVisor installed that way: to update it, run this, then
`sudo systemctl reload docker`:

```sh
cd "$(mktemp -d)" && u=https://storage.googleapis.com/gvisor/releases/release/latest/$(uname -m)
curl -4 -fsSLO "$u/gvisor.tar.bz2" -fsSLO "$u/gvisor.tar.bz2.sha512"
sha512sum -c gvisor.tar.bz2.sha512 && sudo tar -xjf gvisor.tar.bz2 -C /usr/local/bin
```

An installer up to 0.6.0 left `/etc/apt/sources.list.d/gvisor.list` behind when it failed, and every
`apt update` then ends in an error. Running the current one removes it; so does `sudo rm`.

**By hand**, on Debian or Ubuntu (see [gvisor.dev](https://gvisor.dev/docs/user_guide/install/)
for other systems):

```sh
curl -fsSL https://gvisor.dev/archive.key | sudo gpg --dearmor -o /usr/share/keyrings/gvisor-archive-keyring.gpg
echo "deb [arch=$(dpkg --print-architecture) signed-by=/usr/share/keyrings/gvisor-archive-keyring.gpg] https://storage.googleapis.com/gvisor/releases release main" \
  | sudo tee /etc/apt/sources.list.d/gvisor.list
sudo apt-get update && sudo apt-get install -y runsc   # registers runsc with Docker
docker run --rm --runtime=runsc hello-world             # check
```

**Where gVisor cannot run** (an unsupported kernel, some nested virtualization), set
`BRAGNAN_SANDBOX_RUNTIME=runc` (the installer: `--sandbox --no-gvisor`). Programs then run in
standard containers, which share the host's kernel; the health center keeps showing the **Code
sandbox** check as a warning.

## Docker without root

With a rootless Docker, the engine's socket belongs to the person who runs it. The installer writes
what the sandbox and the manager need to reach it in `.env`; by hand, that is:

```bash
BRAGNAN_DOCKER_SOCKET=/run/user/1000/docker.sock   # docker context inspect --format '{{.Endpoints.docker.Host}}'
BRAGNAN_DOCKER_GID=0                               # its group as containers see it
```

The group is `0`, unless the machine has a group `docker`: it is then the number of that group
(`getent group docker`).

gVisor asks the system for a control group, which this Docker may not have, so the installer cannot
register it. Install `runsc`, then write this in `~/.config/docker/daemon.json` and restart Docker
(`systemctl --user restart docker`):

```json
{ "runtimes": { "runsc": { "path": "/usr/bin/runsc", "runtimeArgs": ["--ignore-cgroups"] } } }
```

Programs then have their own kernel, but the memory and processor limits of a run no longer apply:
limit the whole Docker instead, in the systemd slice of the person who runs it (`MemoryMax=` and
`CPUQuota=` of `user-1000.slice`).

## Podman

Podman ignores the runtime a container asks for. The installer therefore gives the sandbox a Podman service of its own, whose
containers all run under gVisor: see [Podman instead of Docker](podman.md#why-the-sandbox-has-its-own-service).

## Turn it on on Coolify or Dokploy

Their templates have the sandbox as an optional service. Install gVisor on the server with
`sudo ./install.sh host --sandbox`, which prints the two values to set on the platform
(`COMPOSE_PROFILES=sandbox` and `BRAGNAN_DOCKER_GID`), then deploy again: see
[Coolify, Dokploy and OpenShip](platforms.md#the-code-sandbox). OpenShip has no optional services.

## Turn it on with Docker Compose

The installer does all of this with `--sandbox`. By hand:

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

**Features, in the interface.** Administrators turn the optional features on and off in
**Administration → Instance → Code sandbox** (ADR-0045): internet access for programs, the
browser, apps in Rust and workshops. The card also shows what the controller can do (gVisor, allowed hosts,
browser, build and workshop images) and what this server has room for; a feature it cannot offer stays
off. Each change applies to the next requests and is audited.

**Off until someone needs them.** All four start turned off. When the assistant needs one that is off, it
says so and asks (design: ADR-0091):

- an **administrator** gets an approval request naming the feature and what it opens. Once approved, the
  feature is turned on for the instance, its image is downloaded if it has one, and the request goes on;
- **anyone else** can send the administrators a request. They get a notification, accept or decline in
  **Administration → Instance → Code sandbox**, and the person is told. One request per person and feature
  waits at a time.

The assistant never turns a feature on by itself: the approval is asked every time, whatever was allowed in
My Bragnan → Permissions.

The variables below set the **initial** state of those features, until an administrator changes
one in the interface.

The worker and the API:

| Variable | Default | Meaning |
|---|---|---|
| `BRAGNAN_SANDBOX_URL` | — | The controller's base URL. Empty: no sandbox. |
| `BRAGNAN_SANDBOX_TOKEN` / `_FILE` | — | The shared token, at least 32 characters. |
| `BRAGNAN_SANDBOX_INTERNET` | `false` | Initially offer **Run code with internet access** (see below). |
| `BRAGNAN_SANDBOX_BROWSER` | `false` | Initially offer the browser tools (see [The browser](#the-browser)); needs internet access. |
| `BRAGNAN_SANDBOX_BROWSER_ENGINE` | chosen in the app, `auto` | Which browser: `auto`, `full`, `light`, `chrome`, `text` or `own` (see [Which browser](#which-browser)). Set here, the app cannot change it. |
| `BRAGNAN_SANDBOX_HELPERS_BROWSER` | chosen in the app, `text` | The browser of [helpers](#the-browser-of-helpers): `text`, `light` or `same`. Set here, the app cannot change it. |
| `BRAGNAN_SANDBOX_OWN_BROWSER` / `_FILE` | set in the app | With `own`, the address of [your own browser](#your-own-browser). |
| `BRAGNAN_SANDBOX_MACHINES` / `_FILE` | set in the app | The codes of [other machines](sandbox-machines.md) that run programs and browsers. Set here, the app cannot change them. |
| `BRAGNAN_SANDBOX_APP_BUILDS` | `false` | Initially let the assistant build apps in Rust (see [App builds](#app-builds)); needs the controller's `BRAGNAN_SANDBOX_BUILD_IMAGE`. |
| `BRAGNAN_SANDBOX_WORKSHOP` | `false` | Initially give each person a workshop (see [Workshops](#workshops)); needs gVisor and the controller's `BRAGNAN_SANDBOX_WORKSHOP_IMAGE`. |

The controller (`bragnan-sandbox`):

| Variable | Default | Meaning |
|---|---|---|
| `BRAGNAN_SANDBOX_TOKEN` / `_FILE` | — | The same token. |
| `BRAGNAN_SANDBOX_IMAGE` | — (compose: the published runtime image) | Image programs run in. |
| `BRAGNAN_SANDBOX_BIND` | `127.0.0.1:8095` | Address it listens on (compose: `0.0.0.0:8095`). |
| `BRAGNAN_SANDBOX_MACHINE_DIR` | — | On [another machine](sandbox-machines.md): the folder of its token and certificate. It then also listens encrypted, and `BRAGNAN_SANDBOX_TOKEN` is not read. |
| `BRAGNAN_SANDBOX_MACHINE_BIND` | `0.0.0.0:8443` | With it, the address it listens on, encrypted. |
| `BRAGNAN_SANDBOX_DOCKER_SOCKET` | `/var/run/docker.sock` | The engine socket. |
| `BRAGNAN_SANDBOX_RUNTIME` | `runsc` | `runsc` (gVisor, required), `runc` (standard containers: an explicit choice) or `auto` (gVisor when available; for development). |
| `BRAGNAN_SANDBOX_MEMORY_MB` | set in the app, 512 | Memory per run, no swap. |
| `BRAGNAN_SANDBOX_CPUS` | set in the app, 1 | CPUs per run. |
| `BRAGNAN_SANDBOX_PIDS` | set in the app, 128 | Processes and threads per run. |
| `BRAGNAN_SANDBOX_WORK_MB` | set in the app, 256 | Size of the run's working directory. |
| `BRAGNAN_SANDBOX_MAX_RUNS` | set in the app, follows the server | Runs at the same time; others wait up to 30 seconds. |
| `BRAGNAN_SANDBOX_EGRESS_ALLOW` | — | Hosts runs with internet access may reach (see below). Empty: none. The installer writes `*`, so that administrators decide in the app. |
| `BRAGNAN_SANDBOX_EGRESS_PRIVATE` | — | Private `host:port` destinations they may reach as well. |
| `BRAGNAN_SANDBOX_PROXY_ON_HOST` | `false` | Allow internet access with the controller outside a container (see below). |
| `BRAGNAN_SANDBOX_BROWSER_IMAGE` | — | The browser image (see [The browser](#the-browser)), downloaded when the browser is turned on and removed when it is turned off. Empty: no browser. The other browsers have its name and a suffix; an image with another name is the only one there is. |
| `BRAGNAN_SANDBOX_BROWSER_MEMORY_MB` | set in the app, follows the server | Memory of each browser, no swap. |
| `BRAGNAN_SANDBOX_BUILD_IMAGE` | — | The app build image (see [App builds](#app-builds)), downloaded when apps in Rust are turned on and removed when they are turned off. Empty: no app builds. |
| `BRAGNAN_SANDBOX_BUILD_MEMORY_MB` | set in the app, follows the server | Memory of each app build, no swap. |
| `BRAGNAN_SANDBOX_BUILD_CPUS` | set in the app, follows the server | CPUs of each app build. |
| `BRAGNAN_SANDBOX_BUILD_WORK_MB` | set in the app, 1024 | Size of an app build's working directory (sources, cache copy, output). |
| `BRAGNAN_SANDBOX_WORKSHOP_IMAGE` | — | The workshop image (see [Workshops](#workshops)), downloaded when workshops are turned on and removed when they are turned off. Empty: no workshops. |
| `BRAGNAN_SANDBOX_WORKSHOP_MEMORY_MB` | set in the app, follows the server | Memory of each open workshop, no swap. |
| `BRAGNAN_SANDBOX_WORKSHOP_CPUS` | set in the app, follows the server | CPUs of each open workshop. |
| `BRAGNAN_SANDBOX_WORKSHOP_DISK_MB` | set in the app, 4096 | What each person's workshop may hold, its saved copies not counted. |
| `BRAGNAN_SANDBOX_WORKSHOP_KEEP_FREE_MB` | set in the app, 5120 | With less free space than this on the disk, no workshop opens and the open ones stop. |
| `BRAGNAN_SANDBOX_WORKSHOP_MAX` | set in the app, follows the server | Workshops open at the same time, beside `BRAGNAN_SANDBOX_MAX_RUNS`; others wait up to 30 seconds. |
| `BRAGNAN_SANDBOX_WORKSHOP_REGISTRIES` | `pypi.org, files.pythonhosted.org, registry.npmjs.org, conda.anaconda.org` | The only hosts an installation reaches, in the format of `BRAGNAN_SANDBOX_EGRESS_ALLOW`. |

### Limits

What the sandbox may take of the server is set in **Administration → Instance → Code sandbox → Limits**, with what is
recommended for this server beside each field (design: ADR-0133). A change applies to what starts next: nothing that is
open is stopped. The same limits are the settings `sandbox_programs`, `sandbox_workshops` and `sandbox_builds` of the
terminal (`bragnan admin settings sandbox`) and of the assistant.

- A field left empty follows the server: it is worked out from its memory and processors, so that the containers never
  take the whole of it, and it changes with them.
- When everything open at once would take more than three quarters of the memory, the field says so. It is still saved.
- When the server changes under a limit set by hand, administrators are told once that another one is recommended.
- A variable of the controller wins over the app, which then shows the limit without letting anyone change it. One that
  holds exactly what is recommended counts as not set: older Compose files passed one for each.

| Limit | How | 2 GB, 1 CPU | 4 GB, 2 CPUs | 8 GB, 4 CPUs | 32 GB, 16 CPUs |
|---|---|---|---|---|---|
| Programs and browsers at the same time | 4 from 16 GB and 4 CPUs, 2 below | 2 | 2 | 2 | 4 |
| Memory of a browser | half of the memory, 768 MB to 1.5 GB | 980 MB | 1.5 GB | 1.5 GB | 1.5 GB |
| Memory of an app build | half of the memory, 1 to 2 GB | 1 GB | 1.9 GB | 2 GB | 2 GB |
| CPUs of an app build | 2 at most | 1 | 2 | 2 | 2 |
| Workshops open at the same time | half of the memory for all of them, 4 at most | 1 | 2 | 2 | 4 |
| Memory of a workshop | a quarter of the memory, 512 MB to 2 GB | 512 MB | 980 MB | 1.9 GB | 2 GB |
| CPUs of a workshop | half of the processors, 1 to 4 | 1 | 1 | 2 | 4 |

Processors are never more than the server has. Every container has no swap and a lower share of the
processors than Bragnan itself, and when the server runs out of memory Linux stops a container first, never
the database. An image is downloaded only if 5 GB stay free on the disk.

Fixed limits: 200,000 characters of code, 20 input files (8 MiB in all), a time limit of 1 to 300
seconds (30 by default), 64 KiB of each output stream, 20 output files of at most 2 MiB (8 MiB in
all).

## In Activity

Each program the assistant runs is kept with its step, so **Activity** shows the code next to
what it printed: the first 64 KiB of it, marked as cut beyond that. **Make it an app** puts a
request in the composer to turn the program into an app you keep in **Apps** and can run again.
You read and send that request yourself; nothing is built until you do.

## Internet access

By default programs have no network at all. To let the assistant fetch data or install pure
Python and JavaScript packages, turn **Internet access for programs** on in **Administration → Instance →
Code sandbox**, or approve it when the assistant asks (design: ADR-0026). The installer leaves the choice of
sites to that screen. On other installs, name the destinations the controller allows first:

```
BRAGNAN_SANDBOX_EGRESS_ALLOW=*        # the sites are then chosen in the app; or a list, which the app cannot go beyond
```

- Entries are host names (`pypi.org`), a domain's subdomains (`*.example.com`, not the domain
  itself) or `*` for any public host, on ports 80 and 443. List a service on your network by
  `host:port` in `BRAGNAN_SANDBOX_EGRESS_PRIVATE` (for example `nas.lan:8080`). Cloud metadata
  addresses are always refused, and a name allowed as public that resolves to a private address
  is refused too.
- The assistant then has **Run code with internet access** next to **Run code**. It asks for your
  approval like other tools that send data out, unless you allowed it. Its result lists every
  host the program tried to reach, and whether it was refused.
- Each such run gets its own internal network whose only way out is a proxy for that run, and no
  DNS: Python (`urllib`, `pip`), Node.js (`fetch`, `npm`) and other tools that honour
  `HTTPS_PROXY` work; anything else has no route.
- `*` lets a program send whatever it was given anywhere. Prefer a short list.
- Administrators can narrow the list without touching the server: under **Internet access for
  programs**, choose **Only these sites** and list them, one per line, in the same format. Each
  request that uses the network sends that list, and the controller allows a destination only
  when both lists do: the interface can never allow more than the controller. To manage the
  sites only in the interface, set `BRAGNAN_SANDBOX_EGRESS_ALLOW=*` on the controller, as the
  installer does, and list the sites there (ADR-0045).

With Docker Compose the controller runs in a container and nothing more is needed: run networks
have no gateway, so a run cannot reach the host. If you run `bragnan-sandbox` directly on a host,
the proxy has to listen on each run network's gateway, which is an address of the host: runs
could then reach every host service listening on all addresses. The controller refuses to start
with egress rules in that case unless `BRAGNAN_SANDBOX_PROXY_ON_HOST=true`; firewall those
services from Docker's bridge networks first.

## The browser

The assistant can open web pages, read them, click, type and keep screenshots and downloads in
Files (design: ADR-0028). The browser is a Chromium started by the controller in a container
locked down like a run, and it reaches pages through the same egress proxy as code with internet
access, so the same allowlist applies to every page and to everything a page loads.

Turn **Browser** on in **Administration → Instance → Code sandbox**, or approve it when the assistant asks:
the sandbox downloads its image, which takes a few minutes, and the switch shows when it is ready. Turning it
off removes the image. The installer names the image of the release; set it yourself on other installs:

```
# The sandbox service
BRAGNAN_SANDBOX_BROWSER_IMAGE=ghcr.io/OWNER/bragnan-sandbox-browser:latest
BRAGNAN_SANDBOX_EGRESS_ALLOW=*
```

- The image is large (about 1.7 GB), and is downloaded only once the browser, or apps in Rust (for
  their screenshots), are on. Build it yourself with `docker build -f deploy/docker/sandbox-browser.Dockerfile -t bragnan-sandbox-browser .`.
- A browser lasts while a request uses it: it closes when the request ends (unless you are driving
  it), after five idle minutes, or at thirty minutes. Each person has at most two at once, and two more for their
  [helpers](#the-browser-of-helpers); each takes one of the controller's run slots (`BRAGNAN_SANDBOX_MAX_RUNS`). When they are
  all taken, a request waits 45 seconds for one, then goes on without.
- Opening a page and clicking or typing ask for your approval, like other tools that send data
  out, unless you allowed them in My Bragnan → Permissions. Reading the page, screenshots and
  downloads do not.
- **Files for forms** (ADR-0052): the assistant can put a file of your Files into a file field of
  the page (a CV for a job application, a scan for a form). It finds the file by name or uses one
  you attached, and asks you **every time**, naming the file and the site, even if you allowed
  browser actions; the answer cannot be remembered. Files of at most 10 MB; trashed and
  quarantined files are refused. The file goes to the page from memory and is not written in the
  browser's container.
- **Payments** (ADR-0054): with a card saved in the vault, the assistant fills a checkout (also in
  the payment provider's frame) without seeing the card, and pays with a step that names the
  amount the page must show. It asks you every time, unless a purchase rule you wrote in
  **Vault → Purchases** covers the payment. While card details are in the page, reads hide them,
  pictures are refused and only that payment step may click. When your bank asks you to confirm,
  the assistant hands the browser to you. Use a virtual card with a spending limit.
- **Sites remember you** (ADR-0152): once signed in to a site in this browser, you are still signed in for your next
  requests. What each site leaves (cookies, local storage) is sealed by the vault, given back only when the assistant
  opens that site for you, and never shown to the model. My Bragnan → Assistant → **Sites that remember you** has the
  list, **Forget** and a switch; a site unused for 90 days is forgotten. A private request neither uses it nor adds to
  it. The rest of the browser goes with the request.
- **It is a real browser** (ADR-0151): a complete Chromium with a window, in your language and at your time. When a
  site asks whether a person is there (a CAPTCHA), the assistant says so and hands you the page; it never answers in
  your place, and does not insist. A site that says it is asked too much is left alone for the time it says.
- **Watch and take over** (ADR-0029): when a request used the browser, its result offers *Watch
  the browser*: pictures of the page as the assistant works. *Take control* lets you click, scroll
  and type on the page yourself; the assistant waits until you give control back (or ten minutes
  after your last input). When the page asks for a file, the live view says which site wants it, and you choose it on your
  device or in your Files; you can also paste text or files, or drop files on the page (ADR-0242). They go through the
  server to the disk of that browser, 1 GB at most, and are gone with it, thirty minutes at most after it started. A whole
  folder cannot be given. When the assistant needs you (to sign in, for example) it asks in the
  result: open the live view, do what it asks, then answer *Done, continue*. What you type goes
  to the page only; it is not logged or saved, and password fields stay hidden from the
  assistant. Taking and giving back control are in the audit log. API tokens cannot use the live
  view. Behind a reverse proxy, the live view is a Server-Sent Events stream like a request's own
  progress: keep response buffering off for `/api/v1/runs/`.
- **Recordings** (ADR-0030): off by default. In My Bragnan → Assistant → Browser, each person can keep a
  picture of the page after each of the assistant's steps, in Files → Browser recordings, for 1 to
  365 days (then deleted for good), and delete them all at once. Nothing is kept while they drive
  the browser or while a password field holds something. There is no video recording.
- With `*` in the allowlist a page can reach any public host. List sites instead to keep the
  assistant to them.

### Which browser

**Administration → Instance → Code sandbox → Which browser** has the list, with the one recommended for this server
(design: ADR-0153). The installer asks too (`--browser light`); its answer is only where the setting starts.

| Browser | For | Memory, at most | Disk | Live view, screenshots, taking over |
|---|---|---|---|---|
| Complete browser (Chromium with a window) | servers with 6 GB of memory or more | 1,050 MB | 1.7 GB | yes |
| Light browser (Chromium without a window) | smaller servers | 800 MB | 1.4 GB | yes |
| Google Chrome | the few sites that refuse the others | 1,100 MB | 2.2 GB | yes |
| Text only (Lightpanda) | reading, on a very small server | 300 MB | 0.35 GB | **no** |
| [Your own](#your-own-browser) | Chrome on a computer of yours, or a rented one | 200 MB here | 0.35 GB | yes |

- The memory is the highest seen while opening the same public pages one after the other, on amd64, on 2026-12-25. A
  heavy page can take more: the limit of each browser is in [Limits](#limits).
- **Automatic** is the complete browser from 6 GB of memory, the light one under it. It follows the server if its memory
  changes.
- Only the chosen one stays on the disk, with the one of helpers. The new one is downloaded first, then the old one is removed.
- **Google Chrome** is not in Bragnan's images: its terms do not allow it. The sandbox downloads Google's package on
  your server, and makes the image there; it makes it again after two weeks, for the security fixes. That needs access to
  `dl.google.com`.
- **Text only** draws nothing: nobody can watch it, take over to sign in, or answer a site that asks for a person. The
  assistant says so when it matters, and proposes another browser.
- **Try it** starts the browser in use and shows what a site sees of it: its name, its language, its time zone, and
  whether it says that a program drives it. It opens no site.

### The browser of helpers

For a big request, the assistant hands parts of the work to helpers, which search and read side by side. A complete browser for each
would take 1 GB of memory every time. They have one of their own (design: ADR-0161), chosen under the list of browsers, by
the installer (`--helpers-browser`) or on the first visit:

- **Text only (Lightpanda)**, unless you choose otherwise: about 300 MB each. Its image takes 0.35 GB of disk, and is downloaded
  with the browser. Until it is there, helpers use the browser of the assistant.
- **Light browser (Chromium)**: about 800 MB each, for sites Lightpanda does not read well.
- **The same as the assistant**: nothing more to download, and the most memory.

A helper that meets a page its browser cannot use (one to look at, to sign in to, or that asks for a person) gives it back: the
assistant opens it in its own browser. With [your own browser](#your-own-browser), helpers use it too, so that no page goes out by
this server instead.

### Hiding that a program drives it

A page can see that a program drives the browser, and some sites refuse on that alone. **Look less like a program**, under
the list of browsers, leaves these marks out (design: ADR-0155). It is off unless an administrator turns it on.

- It works with the **complete browser** and **Google Chrome**. Nothing more is downloaded.
- The browser still says what it is. Nothing is made up about it, or about the computer.
- **Weigh this first**: the terms of many sites forbid programs. They may block the address of your server, or close the
  account the assistant signs in with.
- It changes nothing for sites that refuse the address of your server: [your own browser](#your-own-browser) does.
- The assistant still hands you a check that asks for a person, does not get past a sign-in or a payment, and does not insist.

### Your own browser

One that already runs elsewhere (design: ADR-0154): Chrome on a computer at home, whose address sites know, or a service
that rents browsers. The sandbox keeps the small program that drives it, and no browser.

1. On that computer, start Chrome with a profile kept for this. Close it to stop everything.

   ```sh
   # Linux
   google-chrome --remote-debugging-port=9222 --user-data-dir="$HOME/.bragnan-browser"
   # macOS
   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --remote-debugging-port=9222 --user-data-dir="$HOME/.bragnan-browser"
   # Windows
   "C:\Program Files\Google\Chrome\Application\chrome.exe" --remote-debugging-port=9222 --user-data-dir="%LOCALAPPDATA%\bragnan-browser"
   ```

2. Chrome listens to its own computer only. Bring that port to your server through a private network, and nowhere else:
   **whoever reaches it controls the browser**. With an SSH tunnel opened from that computer:

   ```sh
   ssh -N -R 172.17.0.1:9222:127.0.0.1:9222 you@your-server
   ```

   `172.17.0.1` is what containers call the server (`docker network inspect bridge`); the SSH server has to allow it
   (`GatewayPorts clientspecified`). With Tailscale: `tailscale serve --tcp 9222 tcp://127.0.0.1:9222`, then the address
   of that computer on your tailnet.
3. In **Administration → Instance → Code sandbox → Which browser**, choose **Your own browser** and write its address:
   `http://172.17.0.1:9222`, or the `wss://…` a service gives you. Then **Try it**.

What to know before:

- **Its pages do not go through the filter of the sandbox.** They go out by the network it is on. The driver itself keeps
  it to the [sites you allow](#internet-access), and out of that private network: addresses such as `192.168.1.1`, names such as
  `nas.local`, and public names that lead there. That is weaker than a filter: it is that browser that applies it. A browser
  that itself goes out by a proxy on a private address is refused for the same reason.
- **Live connections are not checked.** A page you allow can open one (a WebSocket) to a site you did not, as many chats
  and dashboards do.
- **Whoever runs that browser can see** the pages everybody's assistant opens on this instance, and their sign-ins.
- Each request has a private window of its own. What you have open there is neither read nor changed.
- **Sites without encryption** (`http://`) do not open: Chrome refuses them in private windows. If you need one, start it with
  `--disable-features=HttpsFirstBalancedModeAutoEnable` too.
- Files it downloads stay where it is: the assistant says so. Sending it a file works.
- A person's [way out](../guide/ways-out.md) does not apply to it: their assistant says so, rather than going out by another way.
- An address on the Internet has to start with `wss://` or `https://`. The whole address is encrypted, as it often holds
  a key; the app shows its host only.
- When that browser is off, the assistant says that it does not answer. Nothing else takes its place.

### An image of your own

Give `BRAGNAN_SANDBOX_BROWSER_IMAGE` another name than `bragnan-sandbox-browser`, or name it by its
content (`…@sha256:…`): it is then the only browser, and the app offers no other. Start from
`deploy/docker/sandbox-browser.Dockerfile`: the controller talks to `services/browser/src/driver.mjs` over standard input
and output, as `nobody`, on a read-only disk with `/tmp` in memory. `BROWSER_ENGINE` in the image says which browser the
driver starts.


## App builds

The assistant writes apps on request in JavaScript, which needs no build and no sandbox
(design: ADR-0032, ADR-0046; the format: [`docs/apps`](../apps/)). With a browser image, the
sandbox takes screenshots of their interface. Apps in Rust are optional: their code is compiled
to WebAssembly and its tests are run by the controller in a dedicated image.

Turn **Apps in Rust** on in **Administration → Instance → Code sandbox**: the sandbox then
downloads its build image, which takes a few minutes, and the switch shows when it is ready.
Turning the option off removes the image. The installer names the image of the release; set it
yourself on other installs (the image is only downloaded once the option is on):

```
# The sandbox service
BRAGNAN_SANDBOX_BUILD_IMAGE=ghcr.io/OWNER/bragnan-sandbox-build:latest
BRAGNAN_SANDBOX_BROWSER_IMAGE=ghcr.io/OWNER/bragnan-sandbox-browser:latest   # for screenshots
```

- The image (about 1.2 GB) holds the Rust toolchain, the app SDK and its few dependencies,
  vendored, and a warm build cache. Builds never have network access: an app can only use the
  SDK, `serde` and `serde_json`, with a fixed `Cargo.toml` and no build script. Build the image
  yourself with `docker build -f deploy/docker/sandbox-build.Dockerfile -t bragnan-sandbox-build .`.
- A build runs `cargo test`, then `cargo build --release` for `wasm32-unknown-unknown`, in a
  container locked down like a run, with the limits above and four minutes at most. It takes one
  of the controller's run slots.
- Without the browser image, builds still compile and test apps but take no screenshots, and
  publishing (which needs one) is not possible until they do.
- People see their drafts as cards in **Apps**. Installing one is for its author alone; publishing
  sends it to the app catalog (see [`docs/apps/registry.md`](../apps/registry.md)).

## Workshops

A run starts from nothing and leaves nothing. In a workshop, the assistant installs software and
finds it again at the next request (design: ADR-0090; for people: [The workshop](../guide/workshop.md)).
Each person has their own: a directory that stays, opened in containers locked down like a run, as
`nobody`, under gVisor. Nothing is installed on the server and nothing runs as root.

Turn **Workshop** on in **Administration → Instance → Code sandbox**: the sandbox downloads its image
(about 300 MB, 750 MB on the disk), and the switch shows when it is ready. The installer names the image
of the release; set it yourself on other installs:

```
# The sandbox service
BRAGNAN_SANDBOX_WORKSHOP_IMAGE=ghcr.io/OWNER/bragnan-sandbox-workshop:latest
```

- **gVisor is required**, with no exception: with `BRAGNAN_SANDBOX_RUNTIME=runc`, workshops are not
  offered.
- **Network.** A command has none. Installing reaches the registries only: PyPI, npm and conda-forge, or
  those of `BRAGNAN_SANDBOX_WORKSHOP_REGISTRIES` (a mirror of yours, for example). A command that needs
  the internet asks the person, needs **Internet access for programs** and reaches the sites allowed there.
- **Disk.** Plan for what each workshop may hold (4 GB) and its three saved copies, compressed. The home
  is measured every two seconds rather than limited by the disk, so a command can pass the limit for a
  moment before it is stopped. `BRAGNAN_SANDBOX_WORKSHOP_KEEP_FREE_MB` protects the server's disk whatever
  happens.
- **Where it is.** Each person has two volumes, `bragnan-workshop-<id>` and
  `bragnan-workshop-<id>-snapshots`, labelled `bragnan.sandbox=workshop`. They are not in Bragnan's
  backups: the list of what is installed is, and people can install everything again from it.
- **Turning it off** removes the image and keeps the volumes. They are deleted when a person empties their
  workshop or when their account is deleted. After uninstalling Bragnan, `docker volume ls -q --filter
  label=bragnan.sandbox=workshop` lists those left.
- **Build the image yourself** with
  `docker build -f deploy/docker/sandbox-workshop.Dockerfile -t bragnan-sandbox-workshop .`.

## Libraries

The runtime image has only the Python and Node.js standard libraries. The **data image**
(`bragnan-sandbox-data`, published beside it) adds Debian's Python packages for everyday data
work: numpy, pandas, scipy, openpyxl and xlrd (spreadsheets), matplotlib (charts, saved as
files), pypdf, python-docx, Pillow, lxml, BeautifulSoup, PyYAML, dateutil and tabulate. It is
larger (about 740 MB instead of 230 MB) and otherwise the same: same entry point, same `nobody`
user, no network unless you allow it. To use it, set this in `.env` and restart the controller:

```sh
BRAGNAN_SANDBOX_IMAGE=ghcr.io/OWNER/bragnan-sandbox-data:latest
```

The assistant is told these libraries may be there and falls back to the standard library when
an import fails. To offer something else, build your own image from either one and point the
controller at it:

```dockerfile
FROM ghcr.io/OWNER/bragnan-sandbox-runtime:latest
USER root
RUN apt-get update && apt-get install -y --no-install-recommends python3-pandas python3-matplotlib \
    && rm -rf /var/lib/apt/lists/*
USER 65534:65534
```

Keep the entry point (`/usr/local/bin/bragnan-run`), `/usr/local/lib/bragnan/` and the `nobody`
user. Without internet access, programs cannot install anything themselves; what people want to
install and keep goes into their [workshop](#workshops).

## MCP servers in the runtime image

People can add MCP servers that run as a program (docs/operations/mcp.md, ADR-0027). Each check
and each tool call starts the program in a sandbox container like a run (a **session**: same
limits, same isolation, network only through the proxy), talks to it over its standard input and
output, and removes the container after the answer. Sessions count against
`BRAGNAN_SANDBOX_MAX_RUNS`, and are closed after two minutes without a message or fifteen minutes
in all.

Programs cannot install anything at start: `/work` is not executable and the image is read-only.
Install the MCP servers you offer in your own runtime image, with pinned versions, and tell people
the command to enter:

```dockerfile
FROM ghcr.io/OWNER/bragnan-sandbox-runtime:latest
USER root
RUN apt-get update && apt-get install -y --no-install-recommends npm python3-pip \
    && npm install -g some-mcp-server@1.2.3 \
    && pip install --break-system-packages --no-cache-dir other-mcp-server==4.5.6 \
    && rm -rf /var/lib/apt/lists/* /root/.npm /root/.cache
USER 65534:65534
```

Here the program would be `some-mcp-server` (or `other-mcp-server`), with its arguments on the
following lines. Set `BRAGNAN_SANDBOX_IMAGE` to the new image and restart the controller. A
server that needs the network also needs internet access for programs on (Administration →
Instance → Code sandbox) and its API's host in `BRAGNAN_SANDBOX_EGRESS_ALLOW`.

## Troubleshooting

- **"The sandbox controller does not answer"**: `docker compose logs sandbox`. A wrong
  `BRAGNAN_DOCKER_GID` shows as a permission error on the socket.
- **"The container engine refuses to start anything"**, or a request that says the sandbox is off: see
  [When nothing starts](#when-nothing-starts).
- **Runs fail with "busy"**: raise how many run at the same time in [Limits](#limits), if the server has room.
- **"killed" results**: the program used more than the memory of a program in [Limits](#limits).
- The controller removes its containers and run networks after every run and any leftovers
  (label `bragnan.sandbox=run`) when it starts.
- **An MCP program "stopped before it answered"**: start it by hand from the image with the
  same arguments (`docker run --rm -i <image> <program> <args…>`) and send it an
  `initialize` line; its error output is never logged by Bragnan, since it may hold secrets.
- **"This sandbox has no network access"**: internet access for programs is on but the
  controller has no `BRAGNAN_SANDBOX_EGRESS_ALLOW` (installs from before the installer wrote it:
  run `install.sh update`, or set it to `*`).
- **"This sandbox has no browser"** (or the health center says so): the browser is on but the
  controller has no `BRAGNAN_SANDBOX_BROWSER_IMAGE`.
- **"This sandbox does not build apps"**: apps in Rust are on but the controller has no
  `BRAGNAN_SANDBOX_BUILD_IMAGE`. A build that ends "killed" needs more
  `BRAGNAN_SANDBOX_BUILD_MEMORY_MB`.
- **"The image could not be downloaded"** under a feature: the reason is the container
  engine's (no space left, registry not reachable, image not found). Fix it, then turn the option
  off and on again. Bragnan also tries by itself after an hour, six hours and a day, then stops.
- **Not enough room for an image**: 5 GB must stay free on the disk. Free some space; the download
  starts by itself within the hour.
- **"The sandbox offers no workshop"**: the controller runs without gVisor, or has no
  `BRAGNAN_SANDBOX_WORKSHOP_IMAGE`; its log says which.
- **"The server's disk is nearly full"**: less than `BRAGNAN_SANDBOX_WORKSHOP_KEEP_FREE_MB` is free.
- **An installation does not find a registry**: another channel or mirror needs its host in
  `BRAGNAN_SANDBOX_WORKSHOP_REGISTRIES`.
- **The browser cannot open a page**: the site is not in `BRAGNAN_SANDBOX_EGRESS_ALLOW`, or it
  loads resources from other hosts that are not. Try the image by hand; with no network, it
  answers with an empty page:

  ```sh
  printf '{"jsonrpc":"2.0","id":1,"method":"read"}\n' \
    | docker run --rm -i --network none "$BROWSER_IMAGE"
  ```

## When nothing starts

Health shows **Code sandbox** with the engine's own message, and administrators are told once. Bragnan has turned the
sandbox off: it tried a program at once, 15 minutes later and 2 hours later, then no more, and no request creates a
container meanwhile (ADR-0127). It looks again when the container engine changes or restarts, or when an
administrator presses **Try again now** in Health.

**The message with an old gVisor**, on a recent kernel:

```text
OCI runtime start failed: starting container: setting up network: creating interfaces from net namespace
"/proc/4242/ns/net": cannot run with network enabled in root network namespace
```

gVisor before August 2024 answers this, and so does the `runsc` package of Ubuntu (`runsc --version` shows
`0.0~20240729.0`). **Each start it refuses leaves a `runsc-sandbox` process** that uses a processor for ever and
that `docker ps` does not show. Versions of Bragnan without this limit tried without end, and a server could end up with hundreds.

To repair the server, in Bragnan's folder:

1. **Stop the controller**, so that nothing is tried meanwhile: `docker compose stop sandbox`.
2. **See what is left**: `pgrep -af runsc-sandbox`. With no program of the sandbox running,
   each line is a leftover.
3. **Restart the server**: `sudo reboot`. It is the only sure way to remove them all, with what the engine keeps
   for them. The controller stays stopped.
4. **Install a recent gVisor**: `./install.sh component add sandbox --install-deps`. It removes the distribution's
   package, installs gvisor.dev's, starts a container with it, and turns the sandbox on again only if that works.
   With gVisor from elsewhere, or by hand, follow [gVisor](#gvisor-required).
5. **Check**: `docker run --rm --runtime=runsc hello-world`, then **Health**, **Try again now**.

Health also counts these leftovers, when the controller could list them. Bragnan does not remove them: that takes root
on the server, which it does not have.

Other messages:

| Health says | Usual cause |
|---|---|
| the engine refuses to start anything | gVisor is too old or damaged, or the kernel does not suit it: `docker run --rm --runtime=runsc hello-world` shows it by hand |
| the program did not start in time | the server is overloaded or short of memory: `top` |
| the image could not be downloaded | no access to the registry, or a full disk: `df -h`, `docker compose logs sandbox` |
| the container engine has no gVisor | `runsc` is not installed, or Docker was not reloaded since: `docker info --format '{{json .Runtimes}}'` |

## Outside Docker Compose

Run `bragnan-sandbox` on a host with Docker as a user in the `docker` group, with the variables
above, and bind it to an address only the worker and the API reach. `bragnan-sandbox check`
exits with 0 when it is healthy.
