# Notifications: email and Web Push

The inbox always works. Email, Web Push, phones (see [mobile.md](mobile.md)) and linked chats
(Telegram, WhatsApp: see [chat-apps.md](chat-apps.md)) are optional delivery channels; people choose in
Your account → Notifications what reaches them, their quiet hours and a daily digest. Design: ADR-0013.

## Email (SMTP)

Set these in the environment of **the worker** (and of the API, so the settings know whether email
is available):

| Variable | Meaning |
| --- | --- |
| `BRAGNAN_SMTP_HOST` | Relay host. Leave empty to turn email off. |
| `BRAGNAN_SMTP_SECURITY` | `starttls` (default, port 587), `tls` (port 465) or `none` (a relay on the same host or private network only). |
| `BRAGNAN_SMTP_PORT` | Overrides the port. |
| `BRAGNAN_SMTP_USERNAME` | Login, when the relay needs one. |
| `BRAGNAN_SMTP_PASSWORD_FILE` | File holding the password (a mounted secret). Preferred over `BRAGNAN_SMTP_PASSWORD`. |
| `BRAGNAN_SMTP_FROM` | Sender, e.g. `Bragnan <bragnan@example.org>`. Required when the host is set. |

How the relay is used:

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
  they can reach the operator. It defaults to the public URL.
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

- **From the app.** Your account → Notifications → *Send a test* creates an urgent notification for
  yourself. It is delivered through every channel that is on, within a minute.
- **From the database.** Delivery outcomes are in `notification_deliveries` (`status`, `reason`):

  | Reason | Meaning |
  | --- | --- |
  | `read` | Read in the app before sending. |
  | `grouped` | Same group just sent. |
  | `rate_limited` | Hourly limit reached. |
  | `no_device` | No browser subscribed. |
  | `disabled` | The person turned the channel off. |
  | `silent` | The subject is silent: kept in the inbox only. |
  | `smtp`, `server_error`, `rate_limited` | The last temporary error, while a retry is pending. |
