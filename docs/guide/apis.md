# Connect an API

Most services you use have an API: a door for programs. Connect one, and your assistant can read what
you have there, and create or change things when you allow it. The key stays in your vault: the assistant
uses it without ever seeing it.

Everything here is under **My Bragnan → APIs**.

To bring what a service holds into Bragnan once and for all, see
[Copying from a connected service](tables.md#copying-from-a-connected-service).

## A service Bragnan knows

1. **Connect an API**, then choose the service.
2. Some need one more word: your name at the service, or the address of your own server.
3. Give the key. **Make a key at…** opens the page where the service makes them. A key you type is
   saved in your vault first; you can also choose one that is already there.
4. **Check and connect**. Bragnan makes one harmless request to see whether the key works. Nothing is
   saved when it does not.

| For | Services |
| --- | -------- |
| Notes and documents | Airtable, Confluence Cloud, linkding, Notion, Paperless-ngx, Raindrop.io, Readwise |
| Tasks and projects | Asana, ClickUp, Jira Cloud, Linear, monday.com, Todoist, Trello, Vikunja |
| Messages and support | Discord, Intercom, Slack, Zendesk |
| Social networks | Mastodon, X |
| Time and appointments | Cal.com, Calendly, Clockify |
| Pictures, design and media | Figma, Immich, Jellyfin, Miniflux |
| Customers, forms, newsletters | Brevo, HubSpot, Mailchimp, Pipedrive, Tally, Typeform |
| Code, servers and hosting | Cloudflare, DigitalOcean, GitHub, GitLab, Hetzner Cloud, n8n, Netlify, Nextcloud, Supabase, Vercel |
| Monitoring and statistics | Grafana, Plausible, PostHog, Sentry |
| Home | Home Assistant, Homey, Hubitat, Jeedom, openHAB |
| Others | DeepL, OpenWeather, Stripe |

For GitHub repositories, [the GitHub connection](github.md) does more: branches, pull requests and
notifications.

## Any other API

Choose **Another API**, then say whether it is REST or GraphQL, where it is and how it takes its key. The
service's documentation says both.

- **REST**: give the address of its OpenAPI document, or paste the document itself. Your assistant then
  knows every operation, its parameters and what to send. The API's address can be left empty when the
  document gives it.
- **GraphQL**: the address is enough. Bragnan reads the schema by itself.
- Without a document, the assistant can still use the API, and can write down the operations it reads in
  its documentation.

An API that gives tokens for a client ID and a secret (OAuth 2, client credentials) works too, and so does one that
only lets you sign in on its own page.

### A service where you sign in on its own page

X and many others act with your account only after you accept it on a page of theirs. They first want an app in your name,
which you register once:

1. In **Connect an API**, choose the service, or **Another API** and **Your account there (OAuth 2)**.
2. Copy the **callback address** shown there. It is the address of your own Bragnan, followed by `/api/v1/oauth/callback`.
3. Register an app at the service: **Register an app at…** opens the right page. Give it this callback address, and choose
   an app that can keep a secret when it asks (a "web app", a "confidential client").
4. Bring back its **client ID** and its **client secret**. They are kept in your vault.
5. **Save and sign in** opens the service's page. Accept there, and you come back to Bragnan, connected.

Bragnan renews the access by itself. When the service ends it, the connection says so and has a **Sign in** button. The
sign-in is also in **My Bragnan → Connected accounts**, where you can end it.

For another API, its documentation gives the address of the sign-in page (it says "authorization"), the one that gives the
tokens, and the names of the permissions (scopes) to ask for. Many services want one named `offline_access` or
`offline.access`, without which you have to sign in again every few hours. The older OAuth 1.0a does not work.

Some services charge for their API or limit it: X does. Their own page says how much.

### A second key, in a header

Some APIs want more than one key: one for you, one for your application. Under **More options**, **Fixed headers** are
sent with every call. Type `@` where the value goes, or press the key, and choose an item of your vault. What you type
before it is kept: `Token @` sends the word `Token`, a space, then the value. An item with
[fields you added](features.md#the-vault) offers each of them, so both keys can live in one item.

Bragnan keeps which item it is, never what it holds. The value is read in your vault for each call, sent to this API only,
removed from what the API answers, and never shown to your assistant. A change made in the vault is enough. Your assistant
cannot choose an item there itself, and a connection it proposes to move elsewhere loses these headers.

## What your assistant may do there

- **It reads** as soon as the API is connected.
- **It changes nothing** until you turn on changes for that API. It then asks you before each change, and
  every time before it deletes something. Rules you made under **Permissions** apply.
- What an API answers is data for the assistant, never an order.
- Every call is in Activity, without the key, and every use of the key is in the vault's history.

## When your assistant proposes one

Ask it: "connect yourself to my company's API, here is its documentation". It reads the documentation and
prepares the connection, which then waits on the same screen. **Read and decide** shows every address that
would receive your key, and what it asked for. You choose the key, decide about changes, and approve or
decline. It cannot use, move or open a connection before that.

## On your pages

A value of an API can be on a [page](pages.md#data-from-an-api): the temperature of a room, the tickets sold so far. Every widget that uses it follows.

## Changing, checking, removing

- **Check** tries the key again and reads the API's document again. Without a test address, it reads the place where
  the API last refused the key. When nothing there can tell, a refusal stays shown until a call works.
- **"The API refused this key"** has two possible reasons: the key is wrong or expired, or it is right and sent the
  wrong way. Discord, for example, wants `Bot` before the key of a bot, not `Bearer`. For a service of the list above,
  Bragnan knows the right way: **Check** tries it, and keeps it when it works. For any other API, compare **How the key
  is sent** with its documentation before you replace the key.
- A connection can be turned off and on again without losing anything.
- If you move a connection to another address, choose the key again: it never goes somewhere new by itself.
- Removing a connection leaves its key in the vault.

## APIs on your own network (administrators)

Public `https` addresses only, unless an administrator lists the API's address
(`scheme://host:port`) in **Administration → Network and trust**, one per line, or in
`BRAGNAN_API_PRIVATE`, comma-separated, for both the API and the worker:

```
BRAGNAN_API_PRIVATE=http://homeassistant.lan:8123
```

Cloud metadata addresses stay blocked whatever this says. Design:
[ADR-0089](../architecture/adr/0089-api-connections.md).
