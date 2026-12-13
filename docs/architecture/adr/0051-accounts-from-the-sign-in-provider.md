# ADR-0051: Accounts created by the sign-in provider

Status: Accepted · Date: 2026-12-13

## Context
Sign-in with an OpenID Connect provider (ADR-0017) only recognised people who already had an
account: the first administrator came from the one-time setup link, everyone else from an
invitation, and each of them then linked the provider from Your account → Security.

That is right when the provider is a general one (a company directory, a public identity
service): being able to sign in there says nothing about being welcome here.

It is in the way when the provider *is* the place that decides who may use the instance. Someone
who hosts instances for others already knows who ordered one and whom that person let in. Their
customer signs in to the host, opens their instance, and is asked for a setup link, a new
password and a manual link, three steps that prove nothing the host had not already proved.

## Decision
Two settings, both off by default, both only read when a provider is configured.

- **`BRAGNAN_OIDC_OWNER_SUBJECT`**: the provider's subject (`sub`) of the person the instance is
  for. While the instance has no user at all, a completed sign-in with exactly that subject
  creates the first administrator: the same tenant, user, personal space and agent as setup with
  a link, under the same lock, with the identity linked and no password. Setup links handed out
  earlier stop working. The token must carry an email address (an account needs one); the name
  and language come from the `name` and `locale` claims when they fit. Anyone else who signs in
  to an instance nobody set up gets "no account", as before.
  Once a user exists the setting does nothing: it never makes an administrator on an instance
  that is set up, and never takes over an existing account.
- **`BRAGNAN_OIDC_CREATE_ACCOUNTS=true`**: on an instance that is set up, a sign-in by an identity
  no account is linked to creates a regular account (not an administrator, with a personal space
  and an agent, like an accepted account-only invitation) when the provider says the address is
  verified and no account uses it. An address that already has an account is never taken over:
  it is linked only under `BRAGNAN_OIDC_LINK_BY_EMAIL`, as before. Disabled accounts stay out,
  and two-step sign-in still applies.
- **Who is trusted with what.** With `CREATE_ACCOUNTS`, the provider decides who gets an account:
  everyone it lets sign in to this client gets one. It must therefore only be turned on for a
  provider that itself limits who may sign in to this instance, never for a public identity
  service. `OWNER_SUBJECT` is what makes the first sign-in safe: being let through by the provider
  is not enough to become the administrator, the subject has to be the one the operator named.
  Both are plain settings the operator writes; nothing a person or the provider sends can turn
  them on.
- **The audit trail** records `bootstrap.complete` with reason `oidc_owner`, and
  `auth.oidc.account_created`.
- **Accounts without a password.** Several changes ask for the password again (two-step sign-in,
  passkeys, linking, API tokens, vault export). `PUT /api/v1/me/password` gives such an account
  its first password: with no current one to ask for, it is accepted only from a session opened
  in the last ten minutes, so a browser left open or a stolen session cannot quietly add a way
  to sign in. The same route changes an existing password and then always asks for the current
  one. Either way the person's other sessions are signed out, the usual password rules apply,
  the attempts are rate limited and audited (`auth.password.set`, `auth.password.change`), and
  API tokens cannot call it. `/me` says whether the account has a password (`has_password`).
- **The interface.** `GET /api/v1/auth/oidc` adds `owner_sign_in`: true while the instance is
  not set up and an owner is named. The setup page then shows "Continue with {name}" instead of
  the form (the setup link stays one click away), and says so when someone else tried. Security
  starts with a Password card; the fields that ask for the password tell an account without one
  to choose it first.
- **Cloud contract.** `BRAGNAN_OIDC_OWNER_SUBJECT`, `BRAGNAN_OIDC_CREATE_ACCOUNTS` and
  `BRAGNAN_OIDC_LINK_BY_EMAIL` join the settings a control plane may set (ADR-0035).

## Consequences
- A hosted instance can be opened with one click by the person it was made for, and by the
  people the host lets in, with no setup link, invitation or linking step.
- If the named owner never signs in, the instance stays without users; the setup link still
  works, and whoever uses it first becomes the administrator, as on any instance.
- The provider's word is final for `CREATE_ACCOUNTS`: taking someone's access away at the
  provider stops new sign-ins, but an account that exists stays until an administrator disables
  it, and a session that is open stays open until it expires or is revoked.
- People created this way have the default time zone (UTC) until they change it in their profile.
- There is still no "forgot my password" by email; an account with no password and no access to
  the provider needs an administrator.
