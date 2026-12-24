# ADR-0148: The hosting account: the way back to it, and the subscription shown in the app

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
- **The host cannot add anything else to the interface**: no text of its own, no HTML, no script, no frame. What a
  host could draw inside the app would have the rights of the person who looks at it.
- **The owner is told, nobody else**: `GET /me` gives `hosting_account_url` to the role `owner` only. The menu of
  their picture shows **Subscription and account**.
- **The subscription is data that Bragnan draws.** A host that also sets `BRAGNAN_CLOUD_SUBSCRIPTION_URL` and a key
  (`BRAGNAN_CLOUD_SUBSCRIPTION_KEY_FILE`) answers `contracts/cloud/v1/subscription.schema.json`: the plan, its price,
  the state of the payment, the limits, the credit left, the larger plans, and the addresses of its own pages. The
  owner then has **Administration → Subscription**, which the line of the menu opens. Everything is checked: names
  have a length, prices a currency, and a link is kept only when it has the origin of the account's page.
- **The key of an instance only reads.** It is the instance's own, the host keeps a hash of it, and it pays and
  changes nothing: an instance that is broken into cannot spend the money of its owner. Moving to a larger plan
  is one press in Bragnan, which opens the page of the host, and one press there to confirm.
- **Asked when somebody looks**, through the egress guard, with a time limit and twenty seconds of memory. Nothing
  asks again by itself. When the host does not answer, the screen says so and still leads to the account.
- **Signing in offers the host's account first** when its address is set: most people of a hosted instance have no
  password of their own there. The email address and the password stay below, for those who have one.
- **Not in the phone app.** The rules of the stores do not let an app lead to a subscription sold elsewhere.

## Consequences
- A host can send people straight into their instance after they sign in, since they find their way back.
- Any host can use it, with the same two settings: nothing names one of them.
- An instance people host themselves does not change: without the settings nothing shows, and the address of the
  subscription answers 404.
- The pages behind the links must ask for their own sign-in: the instance gives them nothing about the person.
- A smaller plan is not offered by the contract: what a person already stores may not fit in it. The host says
  on its own pages how to ask for one.
