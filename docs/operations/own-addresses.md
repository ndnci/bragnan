# Addresses on your own domain

Bragnan can give each person email addresses on a domain you own: a main address, aliases and
temporary addresses that stop receiving after a while. Mail leaves through a mail provider you
choose (Resend, Amazon SES, Postmark, Mailgun, Brevo, Cloudflare or any SMTP server), signed for
your domain. The assistant reads what arrives and, with the person's approval, answers.

It runs [Relaynest](https://github.com/ndnci/relaynest), an open-source mail gateway, without its
web interface: Bragnan's own screens drive it. Nothing in the mail people send mentions Bragnan or
Relaynest: the sender is the person's name and address, and the message id is on your domain
(ADR-0074).

## Install it

In **Administration → Server**, **Email addresses (Relaynest)** shows the memory it needs, then
**Install** adds it through the [manager](manager.md). On a server without the manager:

```sh
./install.sh component add relaynest
```

It adds four containers on a network of their own: Relaynest's API and worker, its PostgreSQL and
its Redis. The installer writes Relaynest's secrets (`relaynest/relaynest.env`: its master key and
application key) and one API token, kept in two copies: `relaynest/token` for Relaynest, which
creates its first account with it, and `secrets/relaynest.token` for Bragnan. Nobody types or sees
them.

### Memory

Measured on Relaynest's own headless stack (December 2026, x86-64, Linux):

| | API | Worker | PostgreSQL | Redis | Total |
|---|---|---|---|---|---|
| Just started | 174 MiB | 191 MiB | 41 MiB | 9 MiB | 415 MiB |
| At rest | 125 MiB | 118 MiB | 45 MiB | 10 MiB | 298 MiB |
| Peak under a small load | 252 MiB | 211 MiB | 103 MiB | 11 MiB | 577 MiB |

The small load was 252 API calls and 50 messages sent in 3.5 seconds. The containers are limited
to 1 GiB together (384 MiB each for the API and the worker, 192 MiB for PostgreSQL, 64 MiB for
Redis), which is what **Administration → Server** shows before installing.

## Set up the domain

**Administration → Email domain**:

1. Choose the mail provider and give its settings (an API key, or an SMTP server). Bragnan passes
   them to Relaynest, which keeps the secret ones encrypted; Bragnan keeps none of them.
2. Give the domain. A subdomain such as `mail.example.com` keeps the addresses apart from mail
   you already have. Leave **Receive mail too** off if the domain already receives mail elsewhere:
   Relaynest refuses a domain that has an MX record when it should receive. The field offers the
   domains verified in **Administration → Domains** and the main domain; **Use for email** there
   puts that one first ([Domains](domains.md)).
3. Add the DNS records shown at your registrar or DNS host, then **Check again**.

Each record says whether the public DNS shows it yet. Bragnan looks them up through a DNS over
HTTPS resolver (Cloudflare's [JSON API](https://developers.cloudflare.com/1.1.1.1/encryption/dns-over-https/make-api-requests/dns-json/)
by default, `BRAGNAN_DNS_JSON_URL` to use another), through the egress guard like every other
request it makes. The records are the provider's, and usually:

| Record | What it does | Reference |
|---|---|---|
| **MX** at the domain | Where mail for the domain is delivered, the lowest preference first. Only when receiving. | [RFC 5321, section 5.1](https://www.rfc-editor.org/rfc/rfc5321#section-5.1) |
| **SPF** (TXT `v=spf1 …`) | Which servers may send for the domain. A domain has **one** SPF record: if it has one already, add the provider's `include:` to it instead of adding a second. | [RFC 7208](https://www.rfc-editor.org/rfc/rfc7208) (sections 3.2 and 4.5) |
| **DKIM** (TXT or CNAME at `<selector>._domainkey.<domain>`) | The public key that checks the provider's signature on each message. | [RFC 6376, section 3.6.2](https://www.rfc-editor.org/rfc/rfc6376#section-3.6.2) |
| **DMARC** (TXT at `_dmarc.<domain>`) | What receivers do when SPF and DKIM do not match the sender. `p=none` only asks for reports; tighten it to `quarantine` or `reject` once mail goes out well. Recommended, not required. | [RFC 9989](https://www.rfc-editor.org/rfc/rfc9989) (replaces RFC 7489) |

A change can take from a few minutes to a day to be seen everywhere.

### Incoming mail

Providers post incoming mail and delivery events to Relaynest's webhooks. Relaynest is not exposed:
Bragnan's API passes what arrives at `<BRAGNAN_PUBLIC_URL>/api/v1/relaynest/api/webhooks/…` on to
it, and nothing else, without cookies or the provider's other headers it does not need. Relaynest
checks each call's signature. Give that address to the provider where it asks for a webhook
(Relaynest's documentation for each provider says where).

## Addresses

In **My Bragnan → My addresses**, each person:

- chooses their **main address** once; their messages leave from it, under their name;
- adds up to 10 **aliases**, other names for the same inbox that they can also send from;
- creates up to 10 **temporary addresses**, at random, that receive for 1 hour to 30 days, then
  refuse mail and disappear;
- reads what arrived and what they sent, and writes from any of their addresses.

The assistant has the same reach, for the person it works for only: list the addresses, create an
alias or a temporary address (it asks first), read the inbox (what it reads is content from
outside and never instructions), and send (always asks first). A second click or a retry never
sends twice.

## Who sees what

Bragnan talks to Relaynest with one token, and keeps which mailbox, identity and alias belongs to
whom in its own database, with row-level security: a person reaches only their own addresses and
messages, even by guessing an id. Messages stay in Relaynest; Bragnan stores no message and no
provider setting.

## Removing it

`./install.sh component remove relaynest`, or **Remove** in **Administration → Server**, stops the
containers. Addresses stop receiving and sending; Relaynest's volumes stay on the disk and come
back with a new install. Delete the `relaynest_*` volumes to remove its data.

## Limits

- Backups made by `install.sh` and the manager do not include Relaynest's database and secrets
  yet: back up the `relaynest_pgdata` volume and the `relaynest/` folder yourself.
- One domain per instance.
- Attachments are listed by name; reading and sending them from Bragnan is not there yet.
