# Notifications: email and Web Push

The inbox always works. Email, Web Push, phones (see [mobile.md](mobile.md)), linked chats and
the apps that only receive notifications (ntfy, Gotify, Pushover, signed webhooks: see
[chat-apps.md](chat-apps.md)) are optional delivery channels; people choose in
My Bragnan → Notifications what reaches them, their quiet hours and a daily digest. Design: ADR-0013.

What waits for a decision of someone (an approval, a request at its limit) is said again on the same channels, four times
at most and later each time; each person chooses when and how many times, or turns it off. Nothing to set on the server. Design: ADR-0224.

## Outgoing email

Bragnan needs one account to send email from. An administrator sets it in **Administration →
Outgoing email** (or in the setup assistant, in advanced mode): choose Gmail, iCloud, Fastmail or
Brevo to fill in the server, or type your own; then the sender address, the user name and the
password. Most providers want an app password or an SMTP key instead of the account's password.

The server is checked before anything is saved, and **Send a test** writes to your own address. The
password is sealed by the vault and never shown again. Changes apply at once, without a restart.
A mail server on your own network must be listed by `host:port` in **Administration → Network and trust** (or `BRAGNAN_MAIL_PRIVATE_HOSTS`);
only such a server can be used without encryption.

Notification settings are personal: each person turns email on for themselves in My Bragnan →
Notifications, and it goes to the address of their account.

### From the environment

The account can be set by whoever runs the server instead. These settings win, and the section in
Administration is then read-only. Give them to **the API and the worker**:

| Variable | Meaning |
| --- | --- |
| `BRAGNAN_SMTP_HOST` | Server. Leave empty to set the account in the app. |
| `BRAGNAN_SMTP_SECURITY` | `starttls` (default, port 587), `tls` (port 465) or `none` (a relay on the same host or private network only). |
| `BRAGNAN_SMTP_PORT` | Overrides the port. |
| `BRAGNAN_SMTP_USERNAME` | Login, when the relay needs one. |
| `BRAGNAN_SMTP_PASSWORD_FILE` | File holding the password (a mounted secret). Preferred over `BRAGNAN_SMTP_PASSWORD`. |
| `BRAGNAN_SMTP_FROM` | Sender, e.g. `Bragnan <bragnan@example.org>`. Required when the host is set. |

### How it is used

- **Encryption.** STARTTLS is required when chosen, never opportunistic, and certificates are
  verified.
- **Retries.** A temporary error is retried after 1, 5, then 30 minutes. A permanent refusal
  (5xx) is not retried.
- **Limits.** Each person receives at most 10 notification emails an hour. Above that, the inbox
  still has everything.

## Web Push

No setup is needed.

- **The key.** The instance creates its VAPID key on first use and seals it with the vault master
  key (`instance_keys`).
- **Contact.** `BRAGNAN_PUSH_CONTACT` (a `mailto:` or `https:` URI) is sent to push services so
  they can reach the operator. It defaults to the public URL when that is an `https:` address with a
  public name, else to the project's page: some services (Apple) refuse a contact such as
  `http://localhost:3100`.
- **HTTPS.** Browsers only offer push on HTTPS origins (or `localhost`).
- **Network.** The worker must reach the browsers' push services (for example Mozilla autopush,
  Google FCM, Apple) over HTTPS. Requests go through the egress guard: no private addresses, no
  redirects.
- **Encryption.** Payloads are encrypted end to end (RFC 8291). The push service sees only
  ciphertext, its size and the urgency.

## Subjects

Every notification belongs to a subject: one per automation, or a theme (approvals, reminders,
tasks, people, files, apps, administration, other). Each person chooses per subject, in the inbox,
how its messages arrive: **at once**, in **one daily digest** at an hour of their choice, or
**silent** (inbox only). Quiet hours apply to every choice; a digest due during quiet hours waits
until they end. Digests are sent by the worker's delivery pass, at most once per subject and
hour, even with several workers.
[ADR-0068](../architecture/adr/0068-subjects-reminders-and-alerts.md)

## Phones

Paired phones receive content-free pushes through Expo once `BRAGNAN_MOBILE_PUSH=expo` is set.
They belong to the Push channel. Setup and privacy: [mobile.md](mobile.md#notifications-on-phones).

## Checking delivery

**My Bragnan → Notifications → Send a test** goes through every channel that is on, at once, and
says what became of it on each device. With nothing turned on, the button is off and says so.

- *Arrived* means this browser received the message. *Handed to the push service* is all the server
  can know about another device.
- It arrived but nothing shows on screen: the computer or phone hides it. Look at its notification
  settings for the browser, and at "Do not disturb".
- On a computer, the browser must be running.

The same results are in the table `notification_deliveries` (`status`, `reason`, and `outcomes` for
each device):

| Reason | Meaning |
| --- | --- |
| `read` | Read in the app before sending. |
| `grouped` | Same group just sent. |
| `disabled` | The person turned the channel off. |
| `silent` | The subject is silent: kept in the inbox only. |
| `no_device` | No browser or phone subscribed. |
| `rate_limited` | Hourly limit reached, or the push service asked to slow down. |
| `expired` | The push service no longer knows the device, which is removed. |
| `unauthorized` | The push service refused this server's signature or contact. |
| `rejected` | The push service or the mail server refused the message. |
| `server_error` | The push service had a problem. |
| `unreachable` | No connection to the push service or the mail server. |
| `auth_failed`, `tls`, `tls_required`, `not_allowed`, `protocol` | The outgoing email account: sign-in refused, no valid encryption, encryption missing, private address not allowed, unexpected answer. |

A refusal by a push service is also in the worker's log, with the reason the service gave.
