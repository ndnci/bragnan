# ADR-0074: Addresses on the instance's own domain, through Relaynest

Status: Accepted · Date: 2026-12-18

## Context
People connect their existing mail accounts to Bragnan (ADR-0021), but many want addresses of
their own on the household's or the company's domain: one to give a shop, one that stops
receiving after a trial, one their assistant answers from. Running a mail server well (deliverability,
signatures, bounces, provider webhooks) is a product of its own. Relaynest, an open-source mail
gateway with an API, already does it over the usual providers (Resend, Amazon SES, Postmark,
Mailgun, Brevo, Cloudflare, SMTP). It had a web interface people sign up in; Bragnan must drive it
from its own screens, and nothing in the mail people send may mention Bragnan.

## Decision
- **Relaynest is an optional part** (`relaynest`), added and removed like the others (ADR-0063):
  on click in Administration → Server, which shows the memory it needs first (1 GiB limit; 300 MiB
  at rest and under 600 MiB under a small load, measured), or `./install.sh component add
  relaynest`. Its API and worker run without the web interface, with their own PostgreSQL and
  Redis on a network of their own (`relaynest`, internal); the API also joins Bragnan's internal
  network, the API and worker the egress network for the provider.
- **No account to create by hand.** Relaynest gained a way to create its first account from files
  (`relaynest:bootstrap`, `RELAYNEST_BOOTSTRAP_*`). The installer writes Relaynest's secrets and a
  random API token, one copy for Relaynest's first account and one for Bragnan
  (`BRAGNAN_RELAYNEST_TOKEN_FILE`). The token is a server secret: never logged, returned or given
  to the model.
- **Bragnan holds the mapping, Relaynest the mail.** One Relaynest workspace serves the instance.
  Bragnan's `own_addresses` table (tenant and user on every row, row-level security on both) says
  which mailbox, identity and alias belongs to whom; every API route and agent tool goes through
  it, so a person reaches only their own addresses and messages, even with another id. Messages and
  the provider's settings stay in Relaynest (its secrets encrypted with its own master key);
  Bragnan stores neither.
- **The domain** is set up by an administrator: the provider and its settings, the domain and
  whether it receives. Bragnan shows the DNS records Relaynest asks for and checks each one through
  a DNS over HTTPS JSON resolver (`BRAGNAN_DNS_JSON_URL`, Cloudflare by default) through the egress
  guard: MX by host, SPF as exactly one `v=spf1` record that holds the provider's mechanism
  (RFC 7208), DKIM by value or target (RFC 6376), DMARC as a `v=DMARC1` record (RFC 9989). One
  domain per instance.
- **Addresses per person**: a main address (a mailbox and a sending identity under the person's
  display name), up to 10 aliases and 10 temporary addresses. A temporary address is a Relaynest
  alias with `expiresAt` (1 hour to 30 days), which Relaynest refuses mail for and removes once
  expired; Relaynest gained that field.
- **Incoming mail** reaches Relaynest through Bragnan: its `PUBLIC_URL` is
  `<BRAGNAN_PUBLIC_URL>/api/v1/relaynest`, and the API passes calls under
  `/api/v1/relaynest/api/webhooks/` on to it (path checked, cookies and authorization removed,
  26 MB at most). Relaynest checks the provider's signature.
- **Agent tools**: list addresses (read), create an alias or a temporary address (asks), read the
  inbox and a message (outside content, ADR-0039: data, never instructions), send (critical:
  always asks), with an idempotency key so a retry never sends twice. Registered only when
  Relaynest is configured.
- **Nothing names Bragnan.** Mailboxes are named by an id, identities by the person's display
  name, and Relaynest builds the message id on the sending domain.

## Consequences
- An instance can offer real addresses without running a mail server, and with any provider
  Relaynest supports.
- One Relaynest token can reach every mailbox: Bragnan's checks are what keep people apart.
  Scoped Relaynest tokens per person would add a second wall; they are not used yet.
- Backups made by `install.sh` and the manager do not include Relaynest's database and secrets
  yet (documented in `docs/operations/own-addresses.md`).
- Bragnan depends on a Relaynest release with the bootstrap and alias expiry; the image is pinned
  in `deploy/compose/compose.yml` (`RELAYNEST_IMAGE` overrides it).
