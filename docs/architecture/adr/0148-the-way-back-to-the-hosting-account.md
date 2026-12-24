# ADR-0148: The way back to the hosting account

Status: Accepted · Date: 2026-12-24

## Context
A person who pays a service to host their Bragnan has two places: the instance, where they are every day, and
the account of the service, with the plan, the payments and the invoices. The service signs them in to the
instance with that account (ADR-0051), but nothing in the instance led back to it. The service therefore showed
its own page first after each sign-in, with a button to press to reach the instance.

Other open source products that are also sold hosted keep people in the product and put one line in its menu,
for the owner only: n8n Cloud ("Admin Panel"), Ghost(Pro) ("Billing", when the host set an address).

## Decision
- **One optional setting, an address**: `BRAGNAN_CLOUD_ACCOUNT_URL`, beside `BRAGNAN_CLOUD_DOMAINS_URL` (ADR-0075)
  and a new optional field of the data plane contract (additive within v1). `https://` only, checked when the
  server starts. It stays in the environment: it belongs to who runs the server, not to its administrators.
- **The host cannot add anything else to the interface**: no text, no HTML, no script, no frame. What a host could
  draw inside the app would have the rights of the person who looks at it.
- **The owner is told, nobody else**: `GET /me` gives `hosting_account_url` to the role `owner` only. The menu of
  their picture shows **Subscription and account**, a plain link in the same tab.
- **Signing in offers the host's account first** when that address is set: most people of a hosted instance have no
  password of their own there. The email address and the password stay below, for those who have one.
- **Not in the phone app.** The rules of the stores do not let an app lead to a subscription sold elsewhere.

## Consequences
- A host can send people straight into their instance after they sign in, since they find their way back.
- An instance people host themselves does not change: without the setting nothing shows.
- The page behind the address must ask for its own sign-in: the instance gives it nothing about the person.
