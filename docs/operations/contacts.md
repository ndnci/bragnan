# Contacts: Google, Outlook, CardDAV and files

People connect their address books in **My Bragnan → Contacts** ([user guide](../guide/contacts.md)). CardDAV servers and vCard files
work without any setup. Google and Outlook use the app registration of the email and calendar sign-in
([OAuth connections](oauth.md)): the same client ID, secret and redirect URI. Design: ADR-0192.

## Google

In the Google Cloud console, on the same project:

1. Enable the **People API**.
2. Add the scope `https://www.googleapis.com/auth/contacts.readonly` to the consent screen, with `openid` and `email`. Google calls it
   sensitive: until it verifies the app, only the test users you list can sign in.

## Microsoft

In Microsoft Entra ID → App registrations, on the same app, add the delegated Microsoft Graph permission `Contacts.Read`, with
`offline_access`, `openid` and `email`. In an organisation, an administrator may have to grant consent for it.

## CardDAV

Addresses must be public and use HTTPS. A server on your own network (Nextcloud, Radicale) is allowed by its origin, in
**Administration → Network and trust** or with `BRAGNAN_CALENDAR_PRIVATE`: the list is the one of the calendars, since the same servers
hold both.

## Turning it off

**Administration → Features → Contacts**, or `BRAGNAN_FEATURE_CONTACTS=off` for the API and the worker. Nothing is read any more, the
assistant loses its tool, and people can still remove what they connected.

## How it runs

The worker looks every five minutes for the address books whose time has come (the job `contacts.sync`, that waits when the server
suffers), ten at a time. Each one is read every six hours. After a failure, the delay doubles from one hour; after 8 failures in a row, or at
once when a password is refused or a sign-in ended, it is left alone until the person asks.

Limits: 10 address books for each person, 10,000 contacts in each, 20 MiB for a file.

For tests only, `BRAGNAN_CONTACTS_GOOGLE_API_URL` points the People API elsewhere (`https://people.googleapis.com` by default); Outlook
follows `BRAGNAN_CALENDAR_GRAPH_API_URL`.

| What people see | What to look at |
|---|---|
| The service refused to give the contacts | The People API is not enabled for the project, or `Contacts.Read` was not granted. |
| Some permissions were not granted | The person unticked the contacts at the sign-in: they sign in again and accept. |
| This address is not allowed from this server | A server on a private network that is not in the list above. |
