# ADR-0272: Signing in to an API on the page of its service

Status: Accepted · Date: 2026-12-30 · Amends ADR-0024 and ADR-0089

## Context
ADR-0089 connects any API whose key a person can make alone, and left out those that only offer a sign-in page. X is one of
them: to post in somebody's name, it wants an app registered by that person and their consent on its own page. Asked to
connect it, the assistant explained how to register the app, then had nowhere to put its ID and its secret.

Bragnan already does all of this for email, calendars, drives and MCP servers (ADR-0024): the redirect with a state and PKCE, the
sealed tokens, their renewal by one worker at a time, the list of connected accounts.

## Decision
- **A new way to sign in, `account`**: the address of the sign-in page, the one that gives the tokens, and the permissions to
  ask for. It is written by hand for any API, and comes with a ready-made service. X is the first.
- **The app belongs to the person**, not to the instance. Its client ID and secret are a login of their vault, chosen or typed
  like any key. An administrator has nothing to set, and nobody uses the app of somebody else.
- **The callback address is on the screen**, with a button to copy it, and the assistant knows it. It is the same for every
  service: `<address of the instance>/api/v1/oauth/callback`.
- **The connection is saved before the sign-in**, with the state `sign_in`. It calls nothing meanwhile, and the assistant is told
  that the person has to sign in, and where. Leaving the service's page loses nothing: the card keeps its button.
- **The tokens are kept by `crates/oauth`**, like those of email. A call opens the token for itself and renews it before it
  expires. The secret of the app never goes to the API: only the address of the tokens receives it.
- **A sign-in is for what it was started for.** The app and the way to sign in are kept with it. If either changed before the
  person came back, the sign-in is refused and its token is not used. A change of the app, of an address or of the permissions
  afterwards ends the sign-in and asks for a new one.
- **How the secret is sent is learned.** Services want it in a header (Basic) or in the body. Bragnan starts with the header,
  tries the body only when the service says that it could not read who the app is, and keeps what worked. Nothing is tried a third
  time.
- **To be signed in for long**, some services want a permission (`offline.access` at X), others a parameter. The first is in
  the list of permissions, the second is added for the addresses that are known to need it (Google, Dropbox).
- **The same guard as for keys** (ADR-0089): public HTTPS addresses, or private ones an administrator listed for APIs; no redirect
  is followed. The page the browser is sent to is shown to the person before they approve what the assistant proposed.
- **On the phone**, a connection of this kind is approved on the site: the service sends the browser back there, where the
  person has a session.

## Consequences
- OAuth 1.0a is not supported: it signs every request in another way.
- The sign-in itself and the renewal of a token go out directly, as they do for email, and not by the way out chosen for APIs:
  only the calls take that one. A service that refuses the address of the server for its sign-in too cannot be connected.
- A service may charge for its API or refuse an app. It says so on its own page, and Bragnan shows the reason it gives by a
  known word, never its text.
- What X accepts was read in its documentation and in its published OpenAPI document. It was not tried with a real app.
