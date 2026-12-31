# ADR-0075: Domains of an instance

Status: Accepted, completed by [ADR-0265](0265-when-the-main-domain-changes.md) · Date: 2026-12-18

## Context
An instance has one address, `BRAGNAN_PUBLIC_URL`. People move to a better domain, keep an old
one alive, want a short one that sends to the real one, or want their own addresses (ADR-0074) on
a domain that already opens Bragnan. Until now that meant editing `.env` or a platform's settings
by hand, with no way to know whether the DNS was right, and nothing about what breaks when the
address changes (passkeys, sign-in return addresses, webhooks).

Bragnan is served four ways, and each one decides who can answer for another domain: Caddy started
by the installer (`tls` profile), a self-hosting platform with its own proxy (Coolify, Dokploy,
OpenShip, ADR-0064), any other reverse proxy, and Bragnan Cloud, whose control plane runs the
instance (ADR-0008, ADR-0035).

## Decision
- **One main domain, any number of extra ones (20 at most).** The main domain stays
  `BRAGNAN_PUBLIC_URL`: it is the only origin the app uses (cookies, passkeys, OAuth and single
  sign-on return addresses, webhooks). Extra domains never serve the app; once verified they
  answer with a permanent redirect to the main domain, path and query kept. One origin keeps every
  security property of the app as it is.
- **`instance_domains`**, one row per extra domain: the name, a random 128-bit token, a status
  (`pending`, `verified`, `failing`), the last problem, whether email uses it and whether the
  hosting platform serves it. Row-level security lets in only those whose role
  allows `connections` (ADR-0096); the two system paths (Caddy's question and the daily check) use the
  system pool and read names and statuses only.
- **Names are normalized once, in `bragnan_core::hostname`**: scheme, final slash and final dot
  removed, lower case, internationalized names to punycode (UTS 46, through `url::Host`), then
  refused when they are an IP address (also a numeric last label, as WHATWG URL parsing does), a
  wildcard, one label only, longer than 253 characters or with a label over 63. The database
  repeats the shape in a `CHECK`. The main domain itself is refused.
- **Verification by DNS, through the resolver of ADR-0074** (DNS over HTTPS JSON behind the egress
  guard): a TXT record `_bragnan.<domain>` holding `bragnan-verification=<token>` proves
  ownership, and the domain must reach this server: its A and AAAA records all among the main
  domain's own addresses (looked up the same way), or a CNAME to the main domain (offered for
  subdomains only). Each record comes back with its own verdict: found, missing, wrong value (with
  what is seen), not checked (the resolver failed), or no address for the main domain. A
  verified domain is checked again every day by the worker, for its address only (the TXT record
  may be removed once verified); one that stops reaching the server becomes `failing`, stops being
  served, and administrators are notified once a day per domain. It becomes `verified` again by
  itself when it is fixed.
- **Who gets a certificate is Bragnan's answer.** `GET /api/v1/domains/allowed?domain=` (public,
  no session) says 200 with the main address for a verified extra domain, 404 for anything else,
  429 past 20 questions a minute per name or 600 a minute in all. Caddy's on-demand TLS asks it
  before every certificate; the web app asks it to redirect.
- **Serving, by installation** (`serving` in the API, decided in this order):
  - **Bragnan Cloud** (`BRAGNAN_CLOUD_DOMAINS_URL` set by the control plane): the screen shows the
    main domain and a link to the account's domain page; adding and changing are refused here. The
    control plane must own the hostname, the certificate and `BRAGNAN_PUBLIC_URL`, and keep a
    former main domain redirecting. The setting is a new optional field of the data plane
    contract (additive within v1); the account page itself is the private repository's work.
  - **A platform Bragnan is connected to** (ADR-0064) that can set domains: Coolify (`PATCH
    /api/v1/services/{uuid}` with the whole `urls` list of the `web` service, then a restart; the
    first URL becomes `SERVICE_URL_WEB`, which is `BRAGNAN_PUBLIC_URL`) and Dokploy
    (`domain.byComposeId`, `domain.create` and `domain.delete` for the `web` service on port 3000
    with Let's Encrypt, `BRAGNAN_PUBLIC_URL` written with `compose.saveEnvironment`, then a
    redeploy). Because it restarts Bragnan, a verified domain goes to the platform on an explicit
    **Serve on …** after a confirmation, not on verification. OpenShip has a domains API, but its
    authentication for that route could not be confirmed from its sources, so it gets the manual
    steps until it is.
  - **The installer's Caddy** (the manager is there and the `tls` profile is on): nothing to do.
    A catch-all site asks before issuing, then redirects; Caddy sends plain HTTP to HTTPS itself.
  - **Anything else** (an own reverse proxy, a platform not connected): the steps to follow, with
    the exact values. Page requests that reach the web app on an extra domain are redirected by it
    (`apps/web/src/lib/hostRedirect.ts`, answers kept a minute per host, 500 hosts at most).
- **Making a domain the main one** is offered for a verified domain, says first what changes
  (passkeys belong to the old domain, the sign-in return addresses to register at Google,
  Microsoft, Dropbox or the single sign-on provider, webhooks, the former domain kept as a
  redirecting extra domain) through Bragnan's own confirmation window, then asks the password again
  when the sign-in is not recent, like the manager's actions (ADR-0063). With the manager it is a
  new closed action, `main_domain`, which runs `install.sh main-domain NAME`: the name is checked
  again by the manager and the script (the same shape), `BRAGNAN_PUBLIC_URL` and, with Caddy,
  `BRAGNAN_DOMAIN` are written, the services are recreated, and `.env` goes back as it was if
  Bragnan does not start. On a connected platform it is the platform call above with the new
  domain first. Elsewhere the steps are shown. The former main domain becomes a verified extra
  domain (no TXT record needed: it was serving this instance). The generic job route refuses
  `main_domain`; only the domains route starts it.
- **Email reuses a verified domain.** **Use for email** marks it and opens the email domain's
  assistant (ADR-0074), which offers the verified domains and the main one, the marked one first.
  Relaynest still checks its own mail records. A domain set up there by name is marked too.
- **Every change is audited**: `admin.domains.add`, `verify`, `mail`, `platform`, `main`, `remove`.
  Removing the main domain is refused; removing a domain the platform serves takes it off the
  platform first.
- The assistant can show the section (`section.domains`) and find it in the settings catalog; it
  has no tool that adds or changes a domain.

## Consequences
- Adding a domain never weakens the app: no new origin, and certificates are issued only for names
  an administrator proved.
- Caddy's question is public. It only says whether a name is a verified domain of this instance,
  which its DNS already says; the rate limits keep it from driving certificate requests.
- Changing the main domain signs nobody out, but passkeys need to be added again and every OAuth
  application must know the new return address before people sign in with it. The screen says so
  before anything changes.
- On a platform, adding a domain restarts Bragnan, once, when the administrator asks.
- A DNS answer can change between the check and a visit (DNS rebinding): nothing trusts it beyond
  deciding whether to redirect or issue a certificate for a name that was proved, and the daily
  check catches a domain that moved away.
- Not verified against the real services: Coolify's and Dokploy's domain calls run against
  stand-ins built from their sources (Coolify v4.7.12, Dokploy v0.31.12), Caddy's configuration is
  validated with `caddy validate` 2.10 but no certificate was issued, and Bragnan Cloud has no
  domain page yet.

## Alternatives considered
- **Serving the app on every domain.** Each domain would be its own origin: separate sessions,
  passkeys that work on one domain only, OAuth return addresses for each. Rejected.
- **Trusting the address records alone, without a TXT token.** Anyone who points a name at a
  shared IP (a platform, a hosting company) could then attach it. Rejected for the first
  verification; kept for the daily check, once the name was proved.
- **Adding to the platform as soon as a domain is verified.** It would restart Bragnan without a
  click. Rejected for an explicit button.
- **Writing `.env` from the API.** The API has no access to the deployment directory, and must not
  (AGENTS.md); the manager already runs fixed commands of the installer.
