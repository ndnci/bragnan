# ADR-0024: OAuth connections: email providers and MCP servers

Status: Accepted · Date: 2026-12-09

## Context
Some services refuse passwords from programs, or are better reached without one. Gmail and
Microsoft 365 want OAuth for IMAP and SMTP (XOAUTH2). MCP servers protect themselves with OAuth
2.1 and expect clients to find the authorization server by themselves. The specification (C-005)
asks for OAuth connections with PKCE, single-use state, encrypted tokens, refresh with rotation,
revocation, scopes shown to the person, and a way to sign in again when access is lost.

A token for someone's mailbox is as sensitive as its password. A sign-in that comes back to
Bragnan must belong to the person who started it. The sign-in redirect is an attack surface
(login CSRF, code injection, open redirect), and so are the addresses an MCP server announces.

## Decision

### Two kinds of client, one store (`crates/oauth`)
- **Apps registered by the administrator.** Google and Microsoft, for email. The client ID and
  secret come from configuration (`BRAGNAN_OAUTH_{GOOGLE,MICROSOFT}_*`, the secret also from a
  file); the endpoints have defaults and can be changed (Microsoft tenant, a test server). An
  unset client ID turns the provider off: the buttons are not shown.
- **MCP servers, found by discovery.** Bragnan sends `initialize` without a token. A `401` points
  to the protected resource metadata (RFC 9728, from `WWW-Authenticate` or the well-known path);
  its `resource` must be the server's address (or share its origin). The authorization server's
  metadata (RFC 8414, then OpenID discovery) must announce the same issuer and PKCE with `S256`,
  else the sign-in is refused (`no_pkce`). Bragnan registers itself as a public client (RFC 7591,
  `token_endpoint_auth_method: none`); a server that insists on a secret gets it kept sealed. A
  server without registration is refused (`no_registration`): enter a token instead. The token
  requests carry the resource (RFC 8707), so tokens are only good for that server.
- Every address (discovered endpoints included) passes the egress guard: public HTTPS only,
  unless its origin is allowed in `BRAGNAN_MCP_PRIVATE` (or is the origin of an endpoint the
  administrator configured).

### The flow
1. Starting a sign-in records an **attempt**: a random state (`bgs_…`, only its SHA-256 is
   stored), a PKCE verifier (sealed), what it is for, and 10 minutes to finish. At most 10
   unfinished attempts per person.
2. The browser goes to the service with `S256`, the state, the scopes and (Google) offline access.
3. The service sends the browser to `/api/v1/oauth/callback`. The attempt is looked up **under
   the session's row-level security** and marked used before anything else: someone else's
   browser, a replayed or forged state, finds nothing (`expired`). Without a session the browser
   is sent to the sign-in page and the attempt is left as it is.
4. The code is exchanged with the verifier. For email, every required scope must be granted
   (`missing_scopes`); the account's address comes from the ID token. The ID token's signature
   is not checked: it comes straight from the token endpoint over TLS (OIDC Core §3.1.3.7) and is
   used only to name the account, never to sign anyone in.
5. The outcome comes back in the URL fragment (`#oauth=<outcome>&section=<section>`), never a
   token or a secret. The page opens the section and says what happened.

### Connections
- One row per sign-in (`oauth_connections`): provider, purpose, account, endpoints, scopes asked
  and granted, status, expiry. The access token, the refresh token and an MCP client secret are
  sealed together (`oauth.tokens`) with the person's tenant key and rewrapped with the others.
- **Refresh with rotation.** A token that expires within 60 seconds is renewed before use, with
  the row locked so that two workers never use the same refresh token. A new refresh token
  replaces the old one; when none is returned the old one is kept. `invalid_grant` (or a refused
  client) marks the connection `needs_reconnect`; nothing more is sent until the person signs in
  again, and what uses it says so. A network failure marks it `unreachable` and is retried later.
- **Sign in again** renews the same connection (the same ID, so the email account or MCP server
  keeps pointing at it).
- **Disconnect** deletes the connection, marks what used it (`needs_sign_in`, `unauthorized`),
  then asks the service to revoke the refresh token (RFC 7009). Microsoft offers no revocation
  endpoint: the page says to remove the access in the account there.
- Your account → Connected accounts lists each connection with its service, account, granted
  scopes, what uses it, its status and when it was last used. Adding, renewing and removing are
  audited (never with a token).

### Email (XOAUTH2)
- An email account signs in with a password or with a connection (`auth = 'oauth'`); it never has
  both. IMAP uses `AUTHENTICATE XOAUTH2`, SMTP `AUTH XOAUTH2`. Google and Microsoft servers are
  fixed by the provider; the account is checked (IMAP and SMTP) before it is saved, and a
  connection that fails the check is removed again.
- Scopes: Google `https://mail.google.com/`; Microsoft `IMAP.AccessAsUser.All`, `SMTP.Send` and
  `offline_access`, plus `openid email` to name the account.

### MCP
- Adding a server without a token that asks for a sign-in answers `sign_in_required`; the page
  offers to sign in. The server is saved waiting for the sign-in, then checked when it comes
  back (its tools go through the same review as before, ADR-0023).
- The server's token, when there is a connection, is the connection's access token, refreshed as
  above. Removing the server removes its connection.

## Consequences
- Email at Google and Microsoft works without app passwords, and each person can withdraw access.
- An administrator must register an app at Google or Microsoft (redirect URI
  `<BRAGNAN_PUBLIC_URL>/api/v1/oauth/callback`) to offer email sign-in; MCP sign-in needs nothing.
- Discovery calls addresses a server announces: they are held to the same egress rules as the
  server itself.
- Not done: signed ID tokens for naming the account (not needed), confidential clients for MCP
  through a pre-registered secret (servers without dynamic registration take a token), and the
  `client_id` metadata document draft.
