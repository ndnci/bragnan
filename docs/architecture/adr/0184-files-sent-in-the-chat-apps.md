# ADR-0184: Files sent in the chat apps

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0022 (chat apps), ADR-0101 (every chat app), ADR-0031 (voice)

## Context

In a chat app, people speak and send pictures more than they type. Bragnan answered “Here I read text messages” to all of it,
although the app itself takes the same files. Each service gives them its own way: an id to exchange, an address that opens
the file, an address that needs the key of the bot, or encrypted bytes.

## Decision

- **A message only says where its files are** (`Kind::Files`, `Attached`), and each app has one way to give their content
  (`ChatChannel::fetch`). 18 apps have it. Microsoft Teams does not: from 2027-03-01 its files need a certificate where Bragnan
  has a secret. Nextcloud Talk gives a bot no access to files, and IRC and XMPP have no common way.
- **A job of the worker fetches them**, not the call of the webhook, which must be answered within seconds. What waits is in
  `chat_received`, under row-level security, without any content. The job waits two seconds and takes everything that came
  meanwhile: the services send an album as separate messages, and people write their question after the picture. The
  words that arrive while the files wait join them; a lock for each chat makes sure they are not lost in between.
- **A recording made in the app is a message; everything else is a file.** The recording is written down, shown as it was
  understood where messages cost nothing, and not kept. A sound sent as a file goes to Files.
- **Who listens is the person's choice** (My Bragnan → Voice). Most people leave it to their browser, which cannot listen in a
  chat: the voice models of the instance are then used if there are any. Otherwise the person is told and given the link. A provider that costs
  money is never picked for them.
- **Files go where files go**: a folder “From chats”, with the same quota, scan and types as an upload. 20 MB each, what Telegram gives a bot
  at most, and 10 a request, as in the app.
- **The key of a bot goes only to the hosts of its service.** An address found in a message is never given a key otherwise.
- **What fails is said once and stops there**: too large, not received, not heard, storage full. The rest of the message goes
  on. The job has three tries, and a file one more when its service does not answer (ADR-0127).

## Consequences

- Slack needs the scope `files:read` and Feishu `im:message:readonly`: an app connected before keeps working for text only until
  its administrator adds it.
- An answer to files comes at least two seconds later than an answer to text.
- signal-cli keeps the files it received in its own volume; Bragnan cannot delete them there.
- No app has been tried with real files yet: the formats follow each service's documentation, and signal-cli's its source.
