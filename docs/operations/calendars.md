# Calendars: Google, Outlook, CalDAV and ICS links

People connect their calendars in **My Bragnan → Calendars** (user guide:
docs/guide/calendars.md). CalDAV servers and ICS links work without any setup. Google and Outlook
need Bragnan to be registered as an app at the provider, like the email sign-in. Design:
ADR-0071.

## Google and Outlook

The calendar sign-in uses the same app registration as the email sign-in
(docs/operations/oauth.md): the same client ID, secret and redirect URI,

```
<BRAGNAN_PUBLIC_URL>/api/v1/oauth/callback
```

Each sign-in asks only for what it needs. A calendar account is its own connection, with the
calendar permissions below and nothing for mail; a person who also signed in for email is
offered the same account (`login_hint`), and Disconnecting one leaves the other.

Enter the client ID and the secret in **Administration → Connected services**: they are used at
once. Or set the variables below for **both the API and the worker**, then restart them: they win
over the app ([Settings](settings.md)). Until then, the provider's button is shown, off, with the
reason, and administrators have a button to set it up.

### Google

In the Google Cloud console, on the project of the email sign-in (or a new one):

1. Enable the **Google Calendar API**.
2. Add these scopes to the consent screen:
   - `https://www.googleapis.com/auth/calendar.calendarlist.readonly`: the list of calendars;
   - `https://www.googleapis.com/auth/calendar.events`: read and write events;
   - `openid` and `email`: who signed in.

   Both calendar scopes are sensitive (not restricted): until Google verifies the app, only the
   test users you list can sign in.
3. The OAuth client of type **Web application** has the redirect URI above.

```
BRAGNAN_OAUTH_GOOGLE_CLIENT_ID=1234-abc.apps.googleusercontent.com
BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET_FILE=/run/secrets/bragnan/google-oauth-secret
```

### Microsoft (Outlook.com, Microsoft 365)

In Microsoft Entra ID → App registrations, on the app of the email sign-in (or a new one with a
**Web** redirect URI above):

1. Add the delegated Microsoft Graph permission `Calendars.ReadWrite`, with `offline_access`,
   `openid` and `email`.
2. In an organisation, an administrator may have to grant consent for it.

```
BRAGNAN_OAUTH_MICROSOFT_CLIENT_ID=00000000-0000-0000-0000-000000000000
BRAGNAN_OAUTH_MICROSOFT_CLIENT_SECRET_FILE=/run/secrets/bragnan/microsoft-oauth-secret
BRAGNAN_OAUTH_MICROSOFT_TENANT=common
```

A sign-in where the person unticked a calendar permission is refused with "Some permissions were
not granted", and nothing is saved.

## CalDAV and ICS links

Nothing to set up. A person gives a CalDAV server's address (or picks iCloud, Fastmail or
Nextcloud), a user name and an app password; Bragnan checks them and finds the calendars
(`/.well-known/caldav`, the principal, then its calendar home). An ICS link is read with
`https://` (a `webcal://` link is read the same way).

Every request goes through the egress guard: addresses on private networks, the loopback and
cloud metadata are refused, and a CalDAV server may not send the password to another host over
plain HTTP. To allow a calendar server on your own network (a Nextcloud on the LAN, a Radicale on
the same machine), list its origin in **Administration → Network and trust**, one per line, or on the
server:

```
# scheme://host:port, comma-separated. Plain http:// is accepted only for these.
BRAGNAN_CALENDAR_PRIVATE=http://nextcloud.lan:8080,http://127.0.0.1:5232
```

## Sync

The worker's `calendar.sync` job runs every two minutes and syncs the accounts that are due:

| Account | Every | How |
|---|---|---|
| Google | 10 minutes | sync tokens: a full read once, then only what changed; `410 Gone` starts over |
| Outlook | 10 minutes | Graph delta on a calendar view from 90 days back to 400 days ahead, already expanded |
| CalDAV | 10 minutes | `sync-collection` (RFC 6578) when the server has it, else the CTag and the ETags |
| ICS link | 30 minutes | the whole file, skipped when its ETag has not changed |

**Sync now** in My Bragnan runs one at once (rate limited per person). After a failure the next
try waits twice as long each time, up to twelve hours; the account shows the problem. A Google or
Outlook account whose sign-in ended shows **Sign in again** and is not synced until then.

Times are stored in UTC with the event's own time zone. Repeating events are stored as series and
expanded for display (RFC 5545 rules, ADR-0071), in their own zone, so they keep their wall-clock
time across daylight saving changes. Outlook sends its series already expanded.

Limits: 20 accounts per person, 50 calendars per account, 20,000 events per calendar, 8 MiB per
ICS file and 16 MiB per CalDAV answer; a larger calendar shows "too large".

## The services' addresses

For tests only, the APIs can be pointed elsewhere; outside production an `http://` address on the
loopback is accepted:

```
BRAGNAN_CALENDAR_GOOGLE_API_URL=https://www.googleapis.com
BRAGNAN_CALENDAR_GRAPH_API_URL=https://graph.microsoft.com
```

## What is stored

CalDAV passwords and ICS addresses (which often carry a private token) are sealed with the
person's tenant key in the account's row; Google and Outlook tokens stay with the OAuth
connection. None of them is shown again, logged or put in a URL. Events, calendars and accounts
are the person's own (row-level security on tenant, workspace and user). Removing an account
deletes its calendars and events from Bragnan and its sign-in (revoked at Google), and changes
nothing at the service.

Event titles, places and notes come from outside: the agent receives them framed as data, never
as instructions (ADR-0039).
