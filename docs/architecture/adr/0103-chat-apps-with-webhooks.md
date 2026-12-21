# ADR-0103: Chat apps that call a webhook

Status: Accepted · Date: 2026-12-21 · Extends [ADR-0101](0101-chat-app-registry.md)

## Context
After the six apps of ADR-0102 come Microsoft Teams, Google Chat, Messenger, LINE, Viber and text
messages (SMS) through Twilio. Their official documentation (read on 2026-12-21) shows that each
one delivers what people write by calling an address of this instance, and proves each call its
own way:

- **Microsoft Teams** sends a token signed by the Bot Framework, whose keys are published in an
  OpenID configuration and endorsed per channel (`msteams`). The token is issued for the bot's app
  ID and names the service address answers must go to. Teams' socket mode, which needs no public
  address, is a public preview for new bots only.
- **Google Chat** sends a Google ID token, issued to `chat@system.gserviceaccount.com` for the
  webhook's address (with the *HTTP endpoint URL* audience). The app answers with the Chat API as a
  service account (`chat.bot` scope, no administrator approval).
- **Messenger** signs each call with the app secret, as WhatsApp does, and only lets a Page answer
  within 24 hours of the person's last message.
- **LINE** signs each call with the channel secret. Replies are free but must come within a minute;
  pushed messages count against a monthly allowance.
- **Viber** signs each call with the bot's token, and the bot tells Viber its webhook address.
  Since February 2024, new bots are only made under a commercial agreement.
- **Twilio** signs each form it posts with the account's auth token, over the exact address it
  called, and wants TwiML back. It answers STOP, START and HELP itself, stops delivering to someone
  who sent STOP, and still calls the webhook with those words.

None of these apps can be tried here with a real account.

## Decision
- **One webhook route, checked by each app.** `ChatChannel::webhook` stays for checks that need
  nothing else (signatures); `ChatChannel::receive`, which the route calls, may use the network, for
  Teams and Google Chat. A `HookReply::Answer` gives the body the service expects (`{}` for Google
  Chat, empty TwiML for Twilio).
- **Tokens are checked here, not by a library**: RS256 only, keys from the service's published key
  set (Microsoft's through its OpenID configuration, Google's `oauth2/v3/certs`), kept 12 hours and
  fetched again at most every 5 minutes for an unknown key, five minutes of clock difference, then
  the issuer, the audience and what each service adds (Teams: the endorsement, the service address,
  the organization's tenant; Google: the signer's address, verified). The addresses of the keys and
  of the token services can only be moved outside production (tests).
- **Answers to Teams go only to Microsoft.** The service address of each conversation is the one
  its last call gave; it must be HTTPS on Microsoft's hosts (`trafficmanager.net`,
  `botframework.com`, `teams.microsoft.com`, `teams.microsoft.us`, `botframework.azure.us`).
  Without one yet, Microsoft's global address is used. Only personal chats of the configured tenant
  are read. A Teams conversation id is long: chat links keep ids of up to 500 characters.
- **The address to give each service** is shown in Administration for the apps marked `callback`
  in the registry (`chat_webhooks` of the instance settings); Viber's is given by the worker when it
  starts, as Telegram's.
- **What each app shows.** Teams: Markdown, and an Adaptive Card when there are buttons
  (`Action.Submit`, the card replaced once one is pressed). Google Chat: its own marks, card buttons,
  the message changed once one is pressed. Messenger and LINE: plain text and quick replies. Viber:
  WhatsApp's marks and a keyboard whose buttons send their data back as a message. SMS: plain text,
  numbered answers (ADR-0102), at most 1,600 characters.
- **Pictures** only where the app takes an upload: Teams (inline, up to 1 MB) and Messenger. Google
  Chat, LINE, Viber and Twilio take pictures only from a public address, which Bragnan does not
  make: charts go as text there.
- **SMS is unlinked with `unlink`**, not `stop`, and a message Twilio marks as an opt-out is left
  alone.
- **Windows and costs.** Messenger has a 24-hour window, like WhatsApp, without a template.
  Notifications are gathered in one message where each message counts (Messenger, LINE, Viber,
  SMS).

## Consequences
- An instance that is not reachable from the internet over HTTPS cannot use these six apps.
- They are marked *not confirmed yet* until someone tries them with a real account.
- A new key of Microsoft or Google is found within five minutes of its first use; a key set that
  cannot be fetched keeps the keys already known.
- LINE's allowance and Twilio's prices are the administrator's to watch; the guide says so, and the
  US registration Twilio requires.
