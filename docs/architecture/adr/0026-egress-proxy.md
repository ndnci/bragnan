# ADR-0026: Egress proxy for sandbox runs with internet access

Status: Accepted · Date: 2026-12-09

## Context
The core's own requests go through the egress guard (`crates/net`): resolve, check every address,
connect to the checked address, no redirects followed, cloud metadata always refused, private
networks only where an administrator allowed them. Code in the sandbox (ADR-0025) has no network
at all, which is safe but limits it: it cannot install a package, fetch a dataset or call an API.

The specification (X-002, §16) asks for an egress proxy that checks the address after DNS and
redirects, blocks metadata, link-local and internal networks unless explicitly allowed, allowlist
rules, and DNS restrictions. A program written by the model is the least trusted client there
is: whatever it can reach, data passed into it can reach too.

## Decision

### The proxy (`crates/net/src/proxy.rs`)
- An HTTP proxy that understands `CONNECT host:port` (HTTPS, and any TLS) and plain `http://`
  requests in absolute form, nothing else. A plain request is rewritten for the origin: origin
  form, the `Host` header set to the host the rules checked, proxy and hop-by-hop headers removed,
  `Connection: close`, so one connection never reaches a second host.
- **Rules first, then the guard.** `Rules` lists host names, `*.domain` for a domain's
  subdomains, or `*` for any public host, on ports 80 and 443; and private `host:port`
  destinations (a LAN service). Empty rules allow nothing. A destination that passes the rules is
  resolved by the proxy, every address is checked by the egress guard (public only, or private
  allowed for a listed private destination; metadata always refused), and the proxy connects to
  an address it checked: a second lookup cannot point elsewhere.
- **Everything is recorded.** Each destination asked for, refused ones included, with why it was
  refused and the bytes sent and received, at most 256 per proxy.

### Sandbox runs with network
- The controller allows network only when `BRAGNAN_SANDBOX_EGRESS_ALLOW` (or `_PRIVATE`) names
  destinations; a run asks for it with `network: true`, otherwise it has none, as before.
- Such a run gets **an internal Docker network of its own**: no route out of the host, created
  for the run and removed after it. The controller starts a proxy for that run on an address of
  that network and gives the program `HTTP_PROXY` and `HTTPS_PROXY` (and the npm and Node.js
  equivalents; a preloaded module routes Node.js 20's `fetch` through it). The run has no DNS
  resolver (`Dns: 127.0.0.1`): names are resolved by the proxy, so DNS cannot carry data out.
- **Where the proxy listens.** When the controller runs in a container of the same engine
  (Docker Compose), it finds its own container, joins the run's network and listens there; the
  network is created without a gateway (`inhibit_ipv4`), so the host has no address on it and
  the run reaches nothing but the proxy. When the controller runs on the host, the proxy listens
  on the network's gateway, an address of the host, and the run can reach the host's services
  that listen on all addresses: this needs `BRAGNAN_SANDBOX_PROXY_ON_HOST=true`, and the
  operations guide says to firewall them.
- The controller's own API refuses requests from the networks of runs in progress, so that a run
  sharing a network with it cannot even reach its health endpoint.
- The run's result lists the destinations, which the agent shows the model.

### In the assistant
`run_code_online` is a second tool, offered only when `BRAGNAN_SANDBOX_INTERNET` is on: the same
as `run_code` with network. Data passed in may leave through it, so it is an **external,
sensitive** tool: the policy asks for approval unless the person allowed it. `run_code` keeps no
network and needs no approval.

## Consequences
- The allowlist is about names: a `CONNECT` to an allowed name carries TLS the proxy cannot read,
  so a server behind a shared front (a CDN) could be reached with another name inside TLS. Keep
  the list short and specific; `*` means "any public host", with the exfiltration that implies.
- Only programs that honour the proxy variables get out; everything else has no route at all,
  which fails closed. Native packages need an executable file system, which `/work` is not
  (`noexec`), so pure Python and JavaScript packages work and compiled extensions do not.
- One network and one proxy per run cost a few hundred milliseconds, only for runs that ask for
  network.
- Tested: the proxy alone (`crates/net/src/proxy.rs`: rules, rewriting, refused and allowed
  destinations, metadata), a run with network against the real engine
  (`crates/sandbox/tests/docker.rs`: allowed private destination reached, others refused, no
  direct route, no DNS, everything removed), and by hand with the controller in a container (no
  route to the host or the controller's API).
