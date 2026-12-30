# OAuth connections: email and calendars at Google and Microsoft, MCP servers, APIs

People can let Bragnan work in another service by signing in there, instead of giving it a
password: their email and calendars at Google or Microsoft, and MCP servers that ask for a
sign-in. Design: ADR-0024; calendars: ADR-0071 and docs/operations/calendars.md.

Each person sees their connections in **My Bragnan → Connected accounts**: the service, the
account, the permissions granted, what uses it, its state and when it was last used. **Check**
asks the service whether it still accepts the connection; **Disconnect** removes it and asks the
service to revoke Bragnan's access.

## Email sign-in with Google or Microsoft

Off until the administrator registers Bragnan as an app at the provider. Then choosing Gmail,
Outlook.com or Microsoft 365 in **My Bragnan → Email → Add an account** shows "Sign in with
Google" / "Sign in with Microsoft". Until then these entries say that the sign-in is not set up,
and administrators have a button to set it up. The account is checked (IMAP and SMTP) before it
is saved; no password is stored. The other providers are listed in
[Email accounts](../guide/email.md).

The redirect URI to register is always:

```
<BRAGNAN_PUBLIC_URL>/api/v1/oauth/callback
```

Enter the client ID and the secret in **Administration → Connected services**, where this address
can be copied: they are checked with the provider, sealed, and used at once. Or set the variables
below in the environment of **both the API and the worker**, then restart them: they win over the app
([Settings](settings.md)).

### Google

1. In the Google Cloud console, create a project, then an OAuth client of type **Web
   application** with the redirect URI above.
2. On the consent screen, add the scope `https://mail.google.com/` (with `openid` and `email`).
   This is a restricted scope: until Google verifies the app, only test users you list can sign
   in, which suits a personal or family instance.
3. Make sure IMAP is allowed for the accounts (Gmail settings, or the Workspace admin console).

```
BRAGNAN_OAUTH_GOOGLE_CLIENT_ID=1234-abc.apps.googleusercontent.com
BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET_FILE=/run/secrets/bragnan/google-oauth-secret
```

### Microsoft (Outlook.com, Microsoft 365)

1. In Microsoft Entra ID → App registrations, register an app with a **Web** redirect URI (above).
   Choose who may sign in (your organisation only, or personal accounts too).
2. Add the delegated permissions `IMAP.AccessAsUser.All`, `SMTP.Send`, `offline_access`, `openid`
   and `email`, and create a client secret.
3. For Microsoft 365, SMTP AUTH must be allowed for the mailboxes (Exchange admin center).

```
BRAGNAN_OAUTH_MICROSOFT_CLIENT_ID=00000000-0000-0000-0000-000000000000
BRAGNAN_OAUTH_MICROSOFT_CLIENT_SECRET_FILE=/run/secrets/bragnan/microsoft-oauth-secret
# Your tenant ID or domain; `common` (the default) accepts any account the app allows.
BRAGNAN_OAUTH_MICROSOFT_TENANT=common
```

The same registration serves the calendar sign-in (**My Bragnan → Calendars**): add the
calendar scopes listed in docs/operations/calendars.md. Each sign-in asks only for its own
permissions, so an email connection never holds calendar access and the other way round. It serves the
address books too (**My Bragnan → Contacts**): see docs/operations/contacts.md.

Microsoft offers no revocation endpoint: after **Disconnect**, people should also remove the app
in their account's security settings. The page tells them.

### Other settings

`BRAGNAN_OAUTH_<PROVIDER>_AUTH_URL`, `_TOKEN_URL` and `_REVOKE_URL` replace the provider's
endpoints (for example a test server). Outside production, an `http://` endpoint on the loopback
is accepted. The client secret may be given directly (`_CLIENT_SECRET`) but a file is better.

## Drives: Google Drive, OneDrive and Dropbox

The same Google and Microsoft apps also sign people in to their drives, with the drive scopes
added; Dropbox has an app of its own (`BRAGNAN_OAUTH_DROPBOX_*`). See docs/operations/drives.md.

## APIs people connect

An API that acts with somebody's account (X, for example) wants an app registered at its service. Each person registers
theirs and gives its client ID and secret, which stay in their vault: there is nothing to set for the instance. The callback
address is the one above. See [Connect an API](../guide/apis.md#a-service-where-you-sign-in-on-its-own-page) and ADR-0272.

## MCP servers

Nothing to configure. When a server asks for a sign-in, or announces one, the person clicks **Sign in**; Bragnan finds the server's authorization server, registers itself there and asks for a
token for that server only. See docs/operations/mcp.md.

## When something goes wrong

The outcome of a sign-in is shown when the browser comes back:

| Message | What to do |
|---|---|
| The sign-in was cancelled | The person refused at the service. Start again. |
| This sign-in expired, was already used, or did not start on a screen of Bragnan | More than 10 minutes passed, the page was reloaded, the browser was signed in to Bragnan as someone else, or the link was written by hand or by an assistant: Bragnan only takes back the sign-ins it started. Start again from the screen where the service is connected. |
| Some permissions were not granted | The person unticked a permission. Sign in again and allow all of them. |
| Signed in, but the mail server refused the access | IMAP (or SMTP AUTH) is turned off for the mailbox. |
| Signed in, but the calendar service refused the access | The Google Calendar API is not enabled for the project, or the Microsoft 365 account has no mailbox. |
| Sign-in with this provider is not set up | The provider's client ID is not set. |

A connection that the service stops accepting (password changed, access removed, refresh token
expired) shows **Sign in again**; Bragnan stops using it until then. The email account or MCP
server that uses it says so too, with a **Sign in again** button.

## What is stored

Tokens are encrypted with the person's tenant key and never shown, logged or put in a URL. An
unfinished sign-in keeps only a hash of its state and the encrypted PKCE verifier, for ten
minutes; the maintenance job deletes it after. See docs/security/data-retention.md.
