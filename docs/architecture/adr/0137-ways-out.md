# ADR-0137: Ways out to the internet

Status: Accepted, extended on 2026-12-28 (searches, email, calendars and models, a choice for each use, going on without it), amended by ADR-0151 (a page that asks for a person, a site asked too much) and ADR-0111 (what is said after an ordinary refusal) · Date: 2026-12-24

## Context
Some sites refuse every address of a data center, whatever is asked and however politely: an online supermarket refused the
server of a member who wanted their shopping done. Nothing in Bragnan could change the address a site sees. Administrators
who know how can put a proxy in front of a whole server, but that also takes what must not go through it (the private
network, the model provider), says nothing when it fails, and is out of reach of a member.

## Decision
- **A way out is a proxy or a VPN the traffic goes through.** Four kinds: an HTTP proxy, a SOCKS5 proxy, a WireGuard file, and a
  device at home by Tailscale. The first two are reached by the core itself. The last two need a program that keeps a tunnel
  open: they run in user space in one optional container, without privileges, and give the core a local HTTP proxy.
- **The person's own home first.** It is free, and the address of a home is the one these sites expect. VPN services come after,
  and most are refused as data centers are. No residential proxy service is listed: the addresses some of them sell come from
  infected devices of people who do not know it.
- **Of the instance or of one member.** The instance's serves everyone. A member's own serves their requests only, comes first, and
  is seen by nobody else, administrators included. Row-level security holds it; the secret is sealed.
- **It says what goes through it** (pages, browser, searches, connected APIs, programs, email, calendars and contacts, models) **and
  when**: always, for listed sites, or once more after a site refused the server's address. The last one is the default: it slows nothing
  down. Each use can have a choice of its own. Email, calendars and models are off until they are chosen: they work from a server, and would
  depend on a home for nothing.
- **The egress guard decides first.** The name of a site is resolved and checked by the core, and the way out is given an address, never a
  name: at the other end of a tunnel to a home, a name could be a printer. Private destinations never go through it, and the
  address of a member's proxy must be public.
- **No fallback unless it is chosen.** When a way out fails, the request fails and says why. Going directly instead would show the address the
  person wanted to keep to themselves. Somebody who only wants to be let in can choose the other way for each way out: Bragnan goes on by the
  server, does not ask the way out again for a minute, and tells the assistant.
- **A search by a way out goes through a relay.** SearXNG has its proxies in its settings, the same for everyone. It gets engines "away" that
  go out by three ports of the worker, closed until a search needs one: the worker then opens one for the time of the search, with a password only
  SearXNG has, and sends what comes by the way out of the person who asks.
- **"Connected" means that sites see another address.** A check compares the address seen through it with the server's own. The same
  address is an error, and such a way out is not used: Tailscale goes out directly, without a word, when no device lets it through.
- **Only a certain refusal of the address counts**: Cloudflare's errors 1005 to 1009 and 1106. A plain 403 proves nothing, a 429 asks to
  slow down, a challenge is for a person. None of them is gone round.
- **The assistant explains and offers, the person decides.** On such a refusal it is told so, and that a way out can help. It cannot add,
  change nor turn on one by itself.

## Alternatives considered
- **`HTTPS_PROXY` for the whole server**: takes everything, for everyone, and fails without saying it.
- **A container with `NET_ADMIN` and `/dev/net/tun`**, as VPN images ask for: more rights than anything else Bragnan runs, for what
  user-space programs do without any.
- **Giving the browser the SOCKS5 proxy itself**: Chromium does not send a name and a password to one, and the guard would no longer
  see where it goes.

## Consequences
- A site can still refuse the address of a VPN. The screen says so before the person pays for one.
- A tunnel to a home needs something that stays on there.
- Whoever runs the way out sees the names of the sites and the amount of traffic, never what HTTPS protects. The screen says it.
- What goes out by itself still goes out directly: the programs of an MCP server that Bragnan starts in the sandbox, the sign-in with Google or
  Microsoft, and the emails of the server itself. The screen lists what a way out is for.
- The relay of searches expects one worker: with several copies, SearXNG may ask one that did not open it, and find nothing.
