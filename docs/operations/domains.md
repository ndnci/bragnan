# Domains

An instance has one **main domain**, the address in `BRAGNAN_PUBLIC_URL`: sign-in, passkeys, links
in emails and the addresses other services call all use it. In **Administration → Domains** an
administrator adds **other domains**: each one is proved through its DNS, then sends its visitors
to the main domain with the same page (a permanent redirect, `301`), or opens [one page](#a-domain-for-one-page) somebody put on the
web. Any verified domain can become the main one, or be used for people's own addresses ([Addresses on your domain](own-addresses.md)).
Design: [ADR-0075](../architecture/adr/0075-instance-domains.md).

## Adding a domain

1. **Add a domain**, and type it: `mydomain.com` or `ai.mydomain.com`. Not an IP address, no
   wildcard. Internationalized names are accepted and stored in their `xn--` form.
2. Create the records shown at your DNS host. Each one has a copy button and says what it is for:

   | Purpose | Type | Name | Value |
   |---|---|---|---|
   | Ownership | TXT | `_bragnan.<domain>` | `bragnan-verification=<code>` |
   | Address of this server | A (and AAAA) | `<domain>` | the addresses of the main domain |
   | or, for a subdomain, an alias | CNAME | `<domain>` | the main domain |

   Use only the addresses shown: another A record would send some visitors elsewhere. Many DNS
   hosts want the name without the domain at the end (`_bragnan`, or `@` for the domain itself).
3. **Check now.** Each record says *Found*, *Missing* (not created, or not seen yet: a new record
   can take from a few minutes to a day), *Wrong value* (with what the DNS shows now) or *Not
   checked* (the resolver did not answer; nothing is wrong with your records). Once both are
   found the domain is **Verified**.

The checks go through the same DNS over HTTPS resolver as the email domain
(`BRAGNAN_DNS_JSON_URL`, Cloudflare by default) and the egress guard. The main domain's addresses
are looked up the same way: a main domain without public addresses (`localhost`, a private name)
cannot give a value to point to.

Every day at 04:00 UTC the worker checks each verified domain again, for its address only: the TXT
record may be removed once the domain is verified. A domain that no longer reaches the server is
**Failing**: it is no longer served, and administrators get a notification (once a day per
domain). It is verified again by itself at the first check that finds it right.

## How the other domains are served

Bragnan says which case it is in under the list.

### Installed with `install.sh` and Caddy (`--domain`)

Nothing to do. Caddy gets a certificate for a verified domain at its first visit, after asking
Bragnan (`on_demand_tls` with `ask http://web:3000/api/v1/domains/allowed`), and the web app sends its
visitors to the main domain. Services and devices that call `/api/` there are answered, without the cookies
of a browser. Names Bragnan does not know get no certificate. Ports 80 and 443 must reach
Caddy for the new names too, which they do when the DNS points to the server.

If you installed before this version, update: the update installs the new `Caddyfile`.

### Coolify or Dokploy, connected in Updates

Once a domain is verified, **Serve on Coolify** (or Dokploy) adds it to Bragnan's `web` service
through the platform's API and restarts Bragnan, which is away for a minute or two. Bragnan asks
first. Removing the domain takes it off the platform the same way.

- **Coolify** needs the token's **write** and **deploy** permissions (as for updates). Bragnan
  writes the whole list of the service's URLs, main domain first: Coolify then sets
  `SERVICE_URL_WEB`, which is `BRAGNAN_PUBLIC_URL`.
- **Dokploy** needs a key that may change the Bragnan service's domains. Bragnan adds a domain for
  the `web` service on port 3000 with a Let's Encrypt certificate, and removes those it added.

Without a connection, or on OpenShip, add the domain to Bragnan's web service in the platform
yourself, with HTTPS: the screen shows the steps. The web app then redirects its visitors.

### Your own reverse proxy

Send the verified domain to Bragnan's web app, like the main domain, with a certificate. Bragnan's
web app redirects its visitors to the main domain by itself: it asks the API whether the host is a
verified domain (once a minute per host) and answers with a `301` (`308` for anything but a read),
path and query kept. Requests under `/api/` are not redirected: they are answered, for the services
and the devices that still have a former main domain.

With Caddy of your own, the [Caddyfile](../../deploy/compose/Caddyfile) of the installer shows the
`on_demand_tls` and catch-all blocks to copy.

### A way in without an open port

With [Tailscale](way-in.md#with-tailscale), the address is the one Tailscale gives: no other domain can be served, and the screen does not offer to add
one. With a [Cloudflare tunnel](way-in.md#with-cloudflare), add each verified domain to the routes of the tunnel, to the service
`http://web:3000`; the web app then redirects its visitors.

### Bragnan Cloud

Your account manages the domains of a hosted instance. The section shows the main domain and a link
to the domains of your account (`BRAGNAN_CLOUD_DOMAINS_URL`, set by the hosting); adding a domain
or changing the main one is refused on the instance itself. The menu of the owner also leads to their subscription
([When you host Bragnan for others](single-sign-on.md#when-you-host-bragnan-for-others)).

## Making a domain the main one

**Make it the main domain** on a verified domain lists what changes, before anything is done. The
list is made from what this instance really uses, with the exact address to give and a button to
copy it:

- **To change at each service**, by an administrator: the return address at Google, Microsoft,
  Dropbox or a sign-on provider, the company directory, the chat apps that call Bragnan, the email
  service of the domain. A return address can be added before the change, beside the current one,
  so that nobody waits.
- **For each person to do**: passkeys belong to a domain, so people sign in once another way, then
  add a passkey again. The list says how many people have a passkey and nothing else: they set a
  password first, or they cannot come back in. Automations that a service starts, bank accounts and
  programs that use a key are here too.
- **What Bragnan does by itself**: Telegram, Viber, Zalo and the events of GitHub get the new
  address, and computers follow it. Phones and browser extensions offer it.

**Keep the former domain.** It stays as a verified domain, sends its visitors to the new one, and
Bragnan still answers the services and the devices that call it
([ADR-0265](../architecture/adr/0265-when-the-main-domain-changes.md)). After the change, the same
list stays on the screen, and marks **Uses the old address** beside what still comes by it; administrators are also told once a week. Once
everything is changed, choose **Everything is changed**: the list goes away, and comes back by
itself if something calls the former domain again. With a proxy of your own, keep sending the
former domain to Bragnan's web app.

Then your password is asked again when your sign-in is not recent, and:

- **with the installer's manager**, the manager runs `./install.sh main-domain <domain>`: it writes
  `BRAGNAN_PUBLIC_URL=https://<domain>` (and `BRAGNAN_DOMAIN` when Caddy is in front) in `.env` and
  recreates the services. If Bragnan does not start, `.env` goes back as it was. The same command
  works by hand on the server;
- **on a connected Coolify or Dokploy**, Bragnan gives the platform the new list of domains with the
  new one first and the platform restarts it;
- **elsewhere** the window shows the steps: set `BRAGNAN_PUBLIC_URL=https://<domain>` where
  Bragnan's settings are, send the domain to the web app in your proxy, restart.

Sign in again at the new address once it is done.

## A domain for one page

**Keep for a page** on a verified domain lets the people of the instance put a [page on the web](../guide/pages.md#put-a-page-on-the-web) there. It needs
**Pages on the web** in **Administration → Features**. Whoever may put a page on the web then finds the domain in **Share → On the web → Address**. A
domain opens one page: the first who chooses it has it, until they take their page off or choose another address.

The domain opens the page at its root, `https://trip.example.org/`. Everything else on it still goes to the main domain, nobody signs in there, and the
page keeps its other address on the main domain. While no page is there, or once its last day has passed, the domain sends its visitors to the main one like
the others. A change can take a minute to be seen.

**Stop keeping for a page** takes the page off this domain only: it stays on the web at its other address. A domain kept for a page cannot become the
main one before that.

With a proxy of your own that redirects the other domains by itself, send this one to Bragnan's web app instead.

## Using a domain for email

**Use for email** on a verified domain opens **Email domain** with that domain filled in. The email
domain's assistant offers the verified domains and the main one; Relaynest still asks for its own
mail records (MX, SPF, DKIM, DMARC), shown there. One email domain per instance.

## The audit log

Adding, verifying, keeping for a page, using for email, serving on a platform, making main, saying that
everything is changed and removing a domain are recorded (`admin.domains.*`), with who did it.

## Troubleshooting

- **The address record is *Wrong value*.** The DNS shows another address than the main domain's.
  With a CDN in front of the main domain (Cloudflare's proxy), point the new domain through the
  same CDN, or use a CNAME for a subdomain.
  See [Behind Cloudflare](install.md#behind-cloudflare).
- **`ERR_SSL_PROTOCOL_ERROR` right after creating a record.** Caddy has no certificate yet: it tries
  again by itself, or at once with `docker compose restart caddy` in the install directory.
- **The main domain shows *No address*.** The main domain has no public DNS record: give the
  instance a public domain first.
- **A verified domain shows a certificate error with Caddy.** Caddy asks Bragnan at the first visit;
  check that the API is up (`./install.sh status`) and the Caddy log (`docker compose logs caddy`).
