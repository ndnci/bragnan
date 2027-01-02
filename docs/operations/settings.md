# Settings: in the app or on the server

Nearly everything is set in the app, by an administrator, and applies at once: nothing has to be
restarted. A few settings stay on the server, in its environment. Design:
[ADR-0083](../architecture/adr/0083-settings-of-the-instance-in-the-app.md).

## What is set in the app

| Screen of Administration | What it sets |
|---|---|
| **Connected services** (`/admin/services`) | [Google, Microsoft](oauth.md) and [Dropbox](drives.md#dropbox), so that people connect their email, calendars and drives by signing in; [where the assistant searches the web and scientific papers](web-search.md); [what trains small models](training.md); [the tool that follows what the requests do](traces.md) |
| **Single sign-on** (`/admin/sign-on`) | The [identity provider](single-sign-on.md) people sign in to Bragnan with |
| **Sign-in security** (`/admin/sign-in-protection`) | How many wrong passwords are accepted before a wait, and the [check against robots](sign-in-security.md) of the sign-in page |
| **Chat apps and phones** (`/admin/chat-apps`) | The [Telegram bot and the WhatsApp number](chat-apps.md), and [notifications on phones](mobile.md#notifications-on-phones) |
| **Limits and retention** (`/admin/retention`) | The largest file, the space per person, the trash, how long a sign-in or a paired device lasts, the details of model calls, requests per minute, the contact given to push services |
| **Network and trust** (`/admin/network`) | The servers of your network Bragnan may reach, app catalogs and trusted publishers |
| **Shared models** (`/admin/providers`) | How many times a busy or unreachable model is tried again, and whether [another provider takes over](../guide/models.md#when-a-model-does-not-answer); how far a request and a [deep research](../guide/deep-research.md) may go, and whether the assistant may start one by itself |
| **Updates** (`/admin/updates`) | Whether beta versions are offered |
| **Outgoing email** (`/admin/outgoing`) | The account Bragnan sends its own [email](notifications.md#outgoing-email) from |

Each service has the steps to follow there, the address to copy and a link to its console. What you
enter is checked before it is saved, with the service itself when there is one: a wrong secret is
refused on the spot.

Secrets are sealed with the vault's key and never shown again, not even to administrators. Settings
that decide who can sign in or what Bragnan can reach ask for your password again, unless you have
just signed in. Every change is in the audit log, without the values.

## From a conversation

An administrator can also ask their assistant: "what is the largest file people can upload?", "keep the
trash for 60 days". It finds the setting, shows its value and gives the link to its screen. It changes
sizes, durations, the limits of requests, what happens when a model does not answer and
learning, and **asks every time**, with the value now and the new one, however free it is.

What asks for a key or for your password on its screen is never changed from a conversation: connected
services, single sign-on, chat apps, network and trust. The assistant gives the link instead. Design:
[ADR-0111](../architecture/adr/0111-the-assistant-knows-bragnan.md).

It can also **propose** a setting that is in the way of a request, on a card that the person accepts, or sends to the
administrators whose role covers it:

| What is proposed | What accepting does |
|---|---|
| Sizes, durations, limits of requests, models that do not answer, learning, research papers, notifications on phones | Applies at once |
| Hosts of the private network Bragnan may reach, updates, counting this installation, a part of the server | Asks for the password, unless you signed in a moment ago |
| A service with a key: web search, chat apps, Google, Microsoft, Dropbox… | Opens its form, filled in, for you to type the key |
| Single sign-on, app catalogs and publishers, trusted proxies, calls from the chat to any address | Never proposed: the assistant gives the link |

Once a request has read a web page or an email, no address and nothing that asks for a password is filled in any more.
Design: [ADR-0140](../architecture/adr/0140-the-assistant-proposes-settings.md).

## Setting them on the server instead

Each of these settings can also be a variable of the environment, for an install that is described
in files. **A variable always wins**: the app then shows the setting as "Set on the server", with the
name of the variable, and nobody can change it there. Give a variable to **both the API and the
worker**, then restart them. Secrets also have a `_FILE` form: the path of a file holding the value.

| Setting | Variables |
|---|---|
| Google | `BRAGNAN_OAUTH_GOOGLE_CLIENT_ID`, `BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET_FILE`, `BRAGNAN_OAUTH_GOOGLE_DRIVE_ACCESS` (`file` or `full`) |
| Microsoft | `BRAGNAN_OAUTH_MICROSOFT_CLIENT_ID`, `BRAGNAN_OAUTH_MICROSOFT_CLIENT_SECRET_FILE`, `BRAGNAN_OAUTH_MICROSOFT_TENANT` |
| Dropbox | `BRAGNAN_OAUTH_DROPBOX_CLIENT_ID`, `BRAGNAN_OAUTH_DROPBOX_CLIENT_SECRET_FILE` |
| Single sign-on | `BRAGNAN_OIDC_ISSUER`, `BRAGNAN_OIDC_CLIENT_ID`, `BRAGNAN_OIDC_CLIENT_SECRET_FILE`, `BRAGNAN_OIDC_NAME`, `BRAGNAN_OIDC_SCOPES`, `BRAGNAN_OIDC_GROUPS_CLAIM`, `BRAGNAN_OIDC_LINK_BY_EMAIL`, `BRAGNAN_OIDC_CREATE_ACCOUNTS` |
| Wrong passwords | `BRAGNAN_SIGN_IN_TRIES`, `BRAGNAN_SIGN_IN_WAIT_MINUTES` |
| How long a code of the [terminal of the server](server-terminal.md) is good | `BRAGNAN_SERVER_TERMINAL_CODE_MINUTES` (`0`, `15`, `60`, `240` or `480`; `60` by default) |
| Check against robots | `BRAGNAN_ROBOT_CHECK` (`off`, `own`, `turnstile`, `hcaptcha`, `recaptcha` or `friendly_captcha`), `BRAGNAN_ROBOT_CHECK_WHEN` (`after_failures` or `always`), `BRAGNAN_ROBOT_CHECK_SITE_KEY`, `BRAGNAN_ROBOT_CHECK_SECRET_FILE` |
| [SAML provider](company-directory.md#saml) | `BRAGNAN_SAML_METADATA_URL`, `BRAGNAN_SAML_METADATA_FILE`, `BRAGNAN_SAML_NAME`, `BRAGNAN_SAML_LINK_BY_EMAIL`, `BRAGNAN_SAML_CREATE_ACCOUNTS` |
| [LDAP directory](company-directory.md#ldap) | `BRAGNAN_LDAP_URL`, `BRAGNAN_LDAP_ENCRYPTION`, `BRAGNAN_LDAP_BASE_DN`, `BRAGNAN_LDAP_BIND_DN`, `BRAGNAN_LDAP_BIND_PASSWORD_FILE`, `BRAGNAN_LDAP_FILTER`, `BRAGNAN_LDAP_CA_CERTIFICATE_FILE`, `BRAGNAN_LDAP_NAME`, `BRAGNAN_LDAP_LINK_BY_EMAIL`, `BRAGNAN_LDAP_CREATE_ACCOUNTS` |
| Telegram | `BRAGNAN_TELEGRAM_BOT_TOKEN_FILE`, `BRAGNAN_TELEGRAM_WEBHOOK_SECRET_FILE`, `BRAGNAN_TELEGRAM_TOPICS` |
| WhatsApp | `BRAGNAN_WHATSAPP_PHONE_NUMBER_ID`, `BRAGNAN_WHATSAPP_ACCESS_TOKEN_FILE`, `BRAGNAN_WHATSAPP_APP_SECRET_FILE`, `BRAGNAN_WHATSAPP_VERIFY_TOKEN_FILE`, `BRAGNAN_WHATSAPP_NUMBER`, `BRAGNAN_WHATSAPP_TEMPLATE` |
| Discord | `BRAGNAN_DISCORD_BOT_TOKEN_FILE` |
| Slack | `BRAGNAN_SLACK_BOT_TOKEN_FILE`, `BRAGNAN_SLACK_APP_TOKEN_FILE` |
| Mattermost | `BRAGNAN_MATTERMOST_URL`, `BRAGNAN_MATTERMOST_BOT_TOKEN_FILE` |
| Rocket.Chat | `BRAGNAN_ROCKETCHAT_URL`, `BRAGNAN_ROCKETCHAT_USER_ID`, `BRAGNAN_ROCKETCHAT_TOKEN_FILE` |
| Zulip | `BRAGNAN_ZULIP_URL`, `BRAGNAN_ZULIP_BOT_EMAIL`, `BRAGNAN_ZULIP_API_KEY_FILE` |
| Matrix | `BRAGNAN_MATRIX_HOMESERVER_URL`, `BRAGNAN_MATRIX_ACCESS_TOKEN_FILE` |
| Microsoft Teams | `BRAGNAN_TEAMS_APP_ID`, `BRAGNAN_TEAMS_APP_PASSWORD_FILE`, `BRAGNAN_TEAMS_TENANT_ID` |
| Google Chat | `BRAGNAN_GOOGLE_CHAT_SERVICE_ACCOUNT_FILE` |
| Messenger | `BRAGNAN_MESSENGER_PAGE_ID`, `BRAGNAN_MESSENGER_PAGE_TOKEN_FILE`, `BRAGNAN_MESSENGER_APP_SECRET_FILE`, `BRAGNAN_MESSENGER_VERIFY_TOKEN_FILE` |
| LINE | `BRAGNAN_LINE_CHANNEL_TOKEN_FILE`, `BRAGNAN_LINE_CHANNEL_SECRET_FILE` |
| Viber | `BRAGNAN_VIBER_TOKEN_FILE` |
| SMS (Twilio) | `BRAGNAN_TWILIO_ACCOUNT_SID`, `BRAGNAN_TWILIO_AUTH_TOKEN_FILE`, `BRAGNAN_TWILIO_FROM` |
| Signal | `BRAGNAN_SIGNAL_URL`, `BRAGNAN_SIGNAL_ACCOUNT` |
| IRC | `BRAGNAN_IRC_SERVER`, `BRAGNAN_IRC_PORT`, `BRAGNAN_IRC_NICK`, `BRAGNAN_IRC_ACCOUNT`, `BRAGNAN_IRC_PASSWORD_FILE`, `BRAGNAN_IRC_CONTACT` |
| XMPP | `BRAGNAN_XMPP_JID`, `BRAGNAN_XMPP_PASSWORD_FILE`, `BRAGNAN_XMPP_SERVER`, `BRAGNAN_XMPP_DIRECT_TLS` |
| Nextcloud Talk | `BRAGNAN_NEXTCLOUD_TALK_URL`, `BRAGNAN_NEXTCLOUD_TALK_SECRET_FILE` |
| Zalo | `BRAGNAN_ZALO_BOT_TOKEN_FILE` |
| Feishu / Lark | `BRAGNAN_FEISHU_SITE`, `BRAGNAN_FEISHU_APP_ID`, `BRAGNAN_FEISHU_APP_SECRET_FILE`, `BRAGNAN_FEISHU_ENCRYPT_KEY_FILE`, `BRAGNAN_FEISHU_VERIFICATION_TOKEN_FILE` |
| WeCom | `BRAGNAN_WECOM_BOT_ID`, `BRAGNAN_WECOM_BOT_SECRET_FILE` |
| DingTalk | `BRAGNAN_DINGTALK_CLIENT_ID`, `BRAGNAN_DINGTALK_CLIENT_SECRET_FILE`, `BRAGNAN_DINGTALK_ROBOT_CODE` |
| ntfy | `BRAGNAN_NTFY_URL`, `BRAGNAN_NTFY_TOKEN_FILE` |
| Gotify | `BRAGNAN_GOTIFY_URL` |
| Pushover | `BRAGNAN_PUSHOVER_APP_TOKEN_FILE` |
| Signed webhooks | `BRAGNAN_NOTIFY_WEBHOOKS`, `BRAGNAN_NOTIFY_WEBHOOKS_PRIVATE` |
| Notifications on phones | `BRAGNAN_MOBILE_PUSH` (`off` or `expo`), `BRAGNAN_EXPO_ACCESS_TOKEN_FILE` |
| Largest file, space per person (MB) | `BRAGNAN_MAX_UPLOAD_MB`, `BRAGNAN_STORAGE_QUOTA_MB` |
| Days in the trash, days of model calls in detail | `BRAGNAN_TRASH_DAYS`, `BRAGNAN_USAGE_DETAIL_DAYS` |
| Sign-in (hours), paired devices (days) | `BRAGNAN_SESSION_TTL_HOURS`, `BRAGNAN_DEVICE_TTL_DAYS` |
| Requests per minute | `BRAGNAN_API_RATE_LIMIT` |
| Contact for browser notifications | `BRAGNAN_PUSH_CONTACT` |
| Servers on your network | `BRAGNAN_MAIL_PRIVATE_HOSTS`, `BRAGNAN_CALENDAR_PRIVATE`, `BRAGNAN_MCP_PRIVATE`, `BRAGNAN_API_PRIVATE`, `BRAGNAN_VAULT_IMPORT_PRIVATE`, `BRAGNAN_IMPORT_SSH_PRIVATE_HOSTS` |
| Proxies in front of Bragnan: Cloudflare (`true` or `false`), your own (addresses or networks) | `BRAGNAN_TRUST_CLOUDFLARE`, `BRAGNAN_TRUSTED_PROXIES` |
| App catalogs, trusted publishers | `BRAGNAN_APP_REGISTRIES`, `BRAGNAN_APP_PUBLISHER_KEYS` |
| New attempts (0 to 10), going on with another provider (`on` or `off`) | `BRAGNAN_MODEL_RETRIES`, `BRAGNAN_MODEL_FAILOVER` |
| How far a request goes: model turns, actions, thousands of tokens, helpers | `BRAGNAN_REQUEST_TURNS`, `BRAGNAN_REQUEST_ACTIONS`, `BRAGNAN_REQUEST_KTOKENS`, `BRAGNAN_REQUEST_HELPERS` |
| Deep research: started by the assistant (`on` or `off`), model turns, actions, thousands of tokens, minutes, helpers, helpers at once | `BRAGNAN_RESEARCH_BY_AGENT`, `BRAGNAN_RESEARCH_TURNS`, `BRAGNAN_RESEARCH_ACTIONS`, `BRAGNAN_RESEARCH_KTOKENS`, `BRAGNAN_RESEARCH_MINUTES`, `BRAGNAN_RESEARCH_HELPERS`, `BRAGNAN_RESEARCH_HELPERS_AT_ONCE` |
| How many times people may let one request go on by itself at these limits (`1`, `2`, `3`, `5`, `10` or `off`; `10` by default) | `BRAGNAN_GO_ON_ALONE` |
| Long conversations and long requests: notes in place of their older part (`on` or `off`; `on` by default), from how many thousands of tokens (10 to 1000; `60` by default) | `BRAGNAN_COMPACTION`, `BRAGNAN_COMPACT_AT_KTOKENS` |
| Whether people may choose how much a request thinks (`on` or `off`; `on` by default) | `BRAGNAN_THINKING_CHOICE` |
| Whether requests are filed under topics by themselves (`auto`, `propose` or `off`), for who chose nothing | `BRAGNAN_TOPICS` |
| The arrangement of the home screen in a browser (`presence`, `presence-thread`, `presence-wide`, `classic`, `workbench`, `focus`), or one the administrators made (`made:list=left,flow=thread`), for who chose nothing | `BRAGNAN_HOME_LAYOUT` |
| The colour of the interface (`violet`, `blue`, `sky`, `teal`, `green`, `amber`, `orange`, `red`, `pink`, `grey`), for who chose nothing | `BRAGNAN_ACCENT` |
| The most the memory of each person spends by itself in a day, in hundredths of the currency (`1` to `10000`, `0` for no limit; `20` by default) | `BRAGNAN_MEMORY_DAILY` |
| Hours a private conversation stays after its last message (`1`, `24`, `168` or `720`; `24` by default) | `BRAGNAN_PRIVATE_HOURS` |
| Private conversations in the list beside the sphere until they are deleted (`on` or `off`; `on` by default) | `BRAGNAN_PRIVATE_LISTED` |
| What writes down what people say when they dictate or send a voice message, for who chose nothing: each person's `device` (the default), this `server` or a `provider`; the identifier of a provider shared with everyone; the model ([Voice](voice.md#for-everyone)) | `BRAGNAN_DICTATION`, `BRAGNAN_DICTATION_PROVIDER`, `BRAGNAN_DICTATION_MODEL` |
| Whether people may have their devices listen for a phrase that wakes Bragnan (`on` or `off`; `on` by default) | `BRAGNAN_WAKE_PHRASE` |
| Requests of the same person tell each other what they find, wait for one another and hand work over, and so do the helpers of a request (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_REQUESTS_TOGETHER` |
| Programs made for a model talk to Bragnan ([Bragnan in other programs](openai-address.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_OPENAI_API` |
| Accounts made and closed by a company directory, by SCIM ([A company directory](company-directory.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_SCIM` |
| Links that show a copy of an answer ([Answers](../guide/answers.md#share-an-answer)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_ANSWER_LINKS` |
| Copies of what was read, kept by a device to open without a connection ([Features](../guide/features.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_OFFLINE_COPIES` |
| Talking to Bragnan from a chat app ([Chat apps](chat-apps.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_CHATS` |
| The page of an app on the web, for people without an account ([Apps](../guide/features.md#apps-skills-apis-and-mcp)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_PUBLIC_APPS` |
| A page somebody arranged, on the web, for people without an account ([Pages](../guide/pages.md#put-a-page-on-the-web)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_PUBLIC_PAGES` |
| Conversations that the members of a shared space have together ([Shared spaces](../guide/profile-and-spaces.md#conversations-of-a-shared-space)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_SPACE_THREADS` |
| Groups of the chat apps tied to a shared space ([Chat apps](../guide/chat-apps.md#a-group-for-a-shared-space)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_GROUP_SPACES` |
| The morning brief each person can turn on ([Inbox](../guide/inbox-subjects.md#the-morning-brief)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_MORNING_BRIEF` |
| Scans and photos of text read by a model that sees pictures ([Models](../guide/models.md#scans-and-photos-of-text)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_READ_SCANS` |
| Folders of people's drives kept in their memory, and up to date ([Drives](drives.md#folders-kept-in-the-memory)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_KEPT_FOLDERS` |
| What people wrote during the day read again at night, for what was not noted ([Reading your day again](../guide/memory-at-night.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_MEMORY_REREAD` |
| People's memory tidied at night ([Tidying the memory](../guide/memory-tidying.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_MEMORY_TIDY` |
| People's address books, read only ([Contacts](contacts.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_CONTACTS` |
| People's bank accounts, read only ([Bank accounts](../guide/bank.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_BANK_ACCOUNTS` |
| What people's phones say of their steps, sleep, heart, weight and workouts ([Health data](../guide/health-data.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_HEALTH_DATA` |
| The online storage people connect ([Drives](drives.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_DRIVES` |
| An earlier message asked again in other words, and the versions of a conversation ([Requests](../guide/features.md#change-a-message)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_EDIT_MESSAGES` |
| What the model thinks at each step of a request, shown while it works and kept in the details of the answer, when its provider gives it ([Answers](../guide/answers.md#while-it-works)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_THOUGHTS` |
| A request can check its answer before it gives it: what was asked becomes a few points, and what does not hold is corrected ([Answers](../guide/answers.md#check-before-answering)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_SELF_CHECK` |
| In a conversation where the person turns it on, Bragnan stops asking before it acts, but for a few things such as paying ([Accept everything](../guide/accept-everything.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_ACCEPT_ALL` |
| A request can be asked for a fast answer, before it leaves or while it works, with fewer searches and less checked; offered after ten minutes of work ([Fast mode](../guide/fast-mode.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_FAST` |
| Under an answer or a message, a better way to go on: longer thinking, other models, a deep research, an automation of what is asked again and again, going first ([Advice](../guide/features.md#advice)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_ADVICE` |
| The same message answered by several models, side by side ([Comparing models](../guide/models.md#comparing-models)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_COMPARE_MODELS` |
| Word, Excel and PowerPoint files written by Bragnan ([Files](../guide/features.md#files)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_OFFICE_FILES` |
| Videos and sounds of other sites that play in an answer after a click, and on a page ([Answers](../guide/answers.md#videos-and-sounds-of-other-sites)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_OUTSIDE_MEDIA` |
| The page of another site, and code that is pasted, on a page of the app ([Pages](../guide/pages.md#a-site-or-your-own-code)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_PAGE_EMBEDS` |
| PeerTube servers whose videos play there too | `BRAGNAN_VIDEO_SITES` |
| What a link in an answer leads to: its title, its picture and its icon, read by the server ([Answers](../guide/answers.md#previews-of-links)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_LINK_PREVIEWS` |
| The assistant that takes care of the server a person moves in from ([Moving from another assistant](../guide/import-from-another-assistant.md#ask-bragnan-to-take-care-of-it)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_IMPORT_ASSISTANT` |
| [Tables](../guide/tables.md) people make, and the tools of the assistant for them (`on` or `off`; `on` by default). Off, what is in them stays | `BRAGNAN_FEATURE_TABLES` |
| [Pages](../guide/pages.md) people arrange with answers, tables, apps, notes and what their day holds, and the tools of the assistant for them (`on` or `off`; `on` by default). Off, they are kept | `BRAGNAN_FEATURE_PAGES` |
| [Texts kept up to date](../guide/pages.md#a-text-kept-up-to-date) on a page: the assistant writes them again as often as each person says, under the monthly cap they set (`on` or `off`; `on` by default). Off, those there are wait, and cost nothing | `BRAGNAN_FEATURE_KEPT_TEXTS` |
| [Homes](../guide/home.md) people connect: the devices of their Home Assistant, openHAB, Jeedom, Homey or Hubitat, seen and commanded, and who they let in (`on` or `off`; `on` by default, and hidden from the menus of each person until they show it) | `BRAGNAN_FEATURE_HOME` |
| The weather of a city on a [page](../guide/pages.md#the-weather), read by the server at [Open-Meteo](https://open-meteo.com/), which is free without a key for what is not commercial (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_WEATHER` |
| What the sites people choose publish, on a [page](../guide/pages.md#news): the server reads their RSS or Atom feeds, at most twice an hour each (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_NEWS` |
| An amount in other currencies on a [page](../guide/pages.md#currencies), with the reference rates of the [European Central Bank](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/), read by the server (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_CURRENCY_RATES` |
| Places the assistant looks for in OpenStreetMap, and [maps](../guide/answers.md#view-map) with their streets (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_MAPS` |
| The assistant begins by itself the tasks people leave to it ([Tasks](../guide/tasks.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_TASKS_ALONE` |
| The assistant proposes better automations and repairs their programs ([Automations](automations.md#automations-that-improve)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_AUTOMATION_CARE` |
| The assistant keeps at a goal, turn after turn ([Goals](../guide/goals.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_GOALS` |
| Notes that name each other between double brackets, and comments beside files ([Notes](../guide/notes.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_LINKED_NOTES` |
| Several people of a shared space in the same text file at the same time ([Notes](../guide/notes.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_WRITE_TOGETHER` |
| Skills, automations, connections and instructions that go together, added at once ([Packs](../guide/packs.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_PACKS` |
| Showing on the screen how something is done, for a skill to be written from it ([Showing how you do it](../guide/demonstrations.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_DEMONSTRATIONS` |
| Models that run on the server ([Local models](local-models.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_LOCAL_MODELS` |
| Software for science, ready in the workshop ([Science kits](kits.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_SCIENCE_KITS` |
| People train small models of their own ([Training](training.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_TRAINING` |
| Reading and changing code on GitHub ([GitHub](../guide/github.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_GITHUB` |
| Results of connected services shown in a page of their own ([MCP](mcp.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_MCP_SCREENS` |
| Talking in real time, through a service that hears and speaks ([Talking in real time](../guide/talk.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_LIVE_TALK` |
| Showing the camera or the screen during such a talk ([Show something](../guide/talk.md#show-something)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_TALK_SIGHT` |
| Calling a phone number for someone, who approves each call ([Phone calls](../guide/phone-calls.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_PHONE_CALLS` |
| Joining a video call for someone, who approves each call, to make its notes ([Calls](../guide/calls.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_JOIN_CALLS` |
| Two people, two languages, one screen that interprets ([Interpreter](../guide/interpreter.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_INTERPRETER` |
| What is said in recordings and videos written down ([Recordings](../guide/recordings.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_RECORDINGS` |
| Reading and using the sites that each person allows in their own browser ([Your own browser](../guide/browser.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_YOUR_BROWSER` |
| The computers people connect to Bragnan ([Your computer](../guide/desktop.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_COMPUTERS` |
| Reaching the internet from another address ([Ways out](../guide/ways-out.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_WAYS_OUT` |
| Giving work to the coding agents that people installed on their own computer ([Coding agents](../guide/coding-agents.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_CODING_AGENTS` |
| Agents that run elsewhere, which people add and the assistant asks ([Agents outside Bragnan](mcp.md#agents-outside-bragnan-a2a)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_OUTSIDE_AGENTS` |
| A card with a limit for a payment, that the person approves ([Virtual cards](../guide/virtual-cards.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_VIRTUAL_CARDS` |
| Signing in with the account of a company or a school ([Single sign-on](single-sign-on.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_SINGLE_SIGN_ON` |
| Roles made by the administrators ([Roles](../guide/roles.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_CUSTOM_ROLES` |
| A terminal of the server in Administration ([Terminal of the server](server-terminal.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_SERVER_TERMINAL` |
| Asking the phones of people for a place, a contact or calendar events ([The phone app](mobile.md#what-your-assistant-can-ask-your-phone)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_YOUR_PHONE` |
| Bragnan on the home screen of phones and on an Apple Watch ([The phone app](mobile.md#on-the-home-screen-and-on-a-watch)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_PHONE_WIDGETS` |
| A message to administrators, once a week, about what is new in the [security check](health.md#security) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_SECURITY_CHECK` |
| A second look at the weighty actions nobody is asked about ([Watched actions](../security/watched-actions.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_SECOND_OPINION` |
| Programs that people write, run before or after an action of the assistant ([Your own checks](../guide/checks.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_OWN_CHECKS` |
| Hidden characters taken out of what is read, a question before a key or a card number leaves ([Watched actions](../security/watched-actions.md)) (`on` or `off`; `on` by default) | `BRAGNAN_FEATURE_TRAPS` |
| Texts from outside read once more by the model for orders to an assistant ([Watched actions](../security/watched-actions.md)) (`on` or `off`; `off` by default) | `BRAGNAN_FEATURE_TRAP_READER` |
| What the assistant does with what it learns (`mode`, `off`, `propose`, `apply` or `all`) | `BRAGNAN_LEARNING` |
| Search on the web (`off`, `searxng`, `brave`, `tavily`, `exa`, `kagi`, `firecrawl`, `perplexity` or `serper`), the address of SearXNG, the key of the service | `BRAGNAN_WEB_SEARCH`, `BRAGNAN_SEARXNG_URL`, `BRAGNAN_WEB_SEARCH_API_KEY_FILE` |
| Scientific papers (`on` or `off`), the contact address, the keys of OpenAlex and Semantic Scholar | `BRAGNAN_PAPERS`, `BRAGNAN_PAPERS_CONTACT`, `BRAGNAN_OPENALEX_API_KEY_FILE`, `BRAGNAN_SEMANTIC_SCHOLAR_API_KEY_FILE` |
| The [search of places](web-search.md#places): the address of a Photon of your own | `BRAGNAN_PLACES_URL` |
| Together AI, to train small models: key, the most for everyone over thirty days | `BRAGNAN_TOGETHER_API_KEY_FILE`, `BRAGNAN_TOGETHER_MONTHLY_USD` |
| A LocalAI that trains small models: address, key | `BRAGNAN_TUNING_LOCALAI_URL`, `BRAGNAN_TUNING_LOCALAI_KEY_FILE` |
| Traces for a tracking tool (`off`, `langfuse` or `otlp`), its address, the project and the secret key of Langfuse, or the header that opens another tool and its value ([Traces](traces.md)) | `BRAGNAN_TRACES`, `BRAGNAN_TRACES_URL`, `BRAGNAN_TRACES_LANGFUSE_PROJECT`, `BRAGNAN_TRACES_LANGFUSE_KEY_FILE`, `BRAGNAN_TRACES_HEADER`, `BRAGNAN_TRACES_HEADER_VALUE_FILE` |
| Who a person finds by name when they invite into a shared space ([Who can be invited by name](../guide/team.md#who-can-be-invited-by-name)) (`invited`: those they invited and the members of the spaces they made; `spaces`: also the members of every space they are in; `everyone`; `nobody`; `invited` by default) | `BRAGNAN_PEOPLE_FOUND` |
| Versions offered | `BRAGNAN_UPDATE_CHANNEL` |
| Updates that install themselves (`none`, `patch`, `minor` or `all`), the hour (`0` to `23`) | `BRAGNAN_AUTO_UPDATES`, `BRAGNAN_AUTO_UPDATE_HOUR` |
| Whether this installation is counted (`on` or `off`; nothing is sent until someone answers), a starting value that the app can change ([what is sent](install-count.md)) | `BRAGNAN_INSTALL_COUNT` |
| Which backups the manager keeps: how many, not older than in days, not more than in GB (`0`: no limit) | `BRAGNAN_BACKUP_KEEP`, `BRAGNAN_BACKUP_KEEP_DAYS`, `BRAGNAN_BACKUP_KEEP_GB` |
| What the code sandbox may take of the server ([Limits](sandbox.md#limits)); set in the environment of the sandbox itself, not of Bragnan | `BRAGNAN_SANDBOX_MAX_RUNS`, `BRAGNAN_SANDBOX_MEMORY_MB`, `BRAGNAN_SANDBOX_CPUS`, `BRAGNAN_SANDBOX_PIDS`, `BRAGNAN_SANDBOX_WORK_MB`, `BRAGNAN_SANDBOX_BROWSER_MEMORY_MB`, `BRAGNAN_SANDBOX_WORKSHOP_MAX`, `BRAGNAN_SANDBOX_WORKSHOP_MEMORY_MB`, `BRAGNAN_SANDBOX_WORKSHOP_CPUS`, `BRAGNAN_SANDBOX_WORKSHOP_DISK_MB`, `BRAGNAN_SANDBOX_WORKSHOP_KEEP_FREE_MB`, `BRAGNAN_SANDBOX_BUILD_MEMORY_MB`, `BRAGNAN_SANDBOX_BUILD_CPUS`, `BRAGNAN_SANDBOX_BUILD_WORK_MB` |
| Which browser the assistant has (`auto`, `full`, `light`, `chrome`, `text` or `own`; [Which browser](sandbox.md#which-browser)) | `BRAGNAN_SANDBOX_BROWSER_ENGINE` |
| The browser of [the helpers of a big request](sandbox.md#the-browser-of-helpers) (`text`, `light` or `same` as the assistant) | `BRAGNAN_SANDBOX_HELPERS_BROWSER` |
| Whether the browser [hides that a program drives it](sandbox.md#hiding-that-a-program-drives-it) (`true` or `false`), with `full` or `chrome` | `BRAGNAN_SANDBOX_BROWSER_CAMOUFLAGE` |
| Where [your own browser](sandbox.md#your-own-browser) is, for the choice `own`; it may hold a key, and is encrypted | `BRAGNAN_SANDBOX_OWN_BROWSER` |
| The [other machines](sandbox-machines.md) where programs and browsers run: the code of each one, encrypted, eight at most; in **Administration → Instance** | `BRAGNAN_SANDBOX_MACHINES`, `BRAGNAN_SANDBOX_MACHINES_FILE` |
| How a container that fails is started again: `unless-stopped` with Docker, `on-failure:50` with [Podman](podman.md), written by the installer; read by `compose.yml` | `BRAGNAN_RESTART` |
| What runs Bragnan: `docker`, `podman`, or `none` for an install [without containers](without-containers.md); written by the installer, and not changed afterwards | `BRAGNAN_ENGINE` |
| Where the worker listens for [a search by your own way out](web-search.md), for the time of that search: every address of its container, or one address of the machine without containers, given by the installer | `BRAGNAN_SEARCH_RELAY_ADDR` |
| The most memory each service may take, in **Administration → Server** where the [manager](manager.md) is installed, or with `./install.sh memory NAME MB`; read by `compose.yml` | `BRAGNAN_API_MEMORY`, `BRAGNAN_WORKER_MEMORY`, `BRAGNAN_WEB_MEMORY`, `BRAGNAN_VOICE_MEMORY`, `BRAGNAN_LOCAL_MODELS_MEMORY`, `BRAGNAN_ANTIVIRUS_MEMORY`, `BRAGNAN_SEARCH_MEMORY`, `BRAGNAN_SIGNAL_MEMORY` |

A variable that holds the default value (`BRAGNAN_TRASH_DAYS=30`) counts as not set: older compose
files passed one for every setting, and those installs can be set in the app too.

## How free the assistant is

How much Bragnan does without asking is in **Administration → Autonomy** ([guide](../guide/autonomy.md)), never in
a variable. `BRAGNAN_INSTALL_MODE` (`careful`, `free_for_admins` or `free`), which the installer writes, only says
what the first visit starts from.

## Which browser

Which [browser](sandbox.md#which-browser) the assistant has is in **Administration → Instance → Code sandbox**.
`BRAGNAN_INSTALL_BROWSER` (`auto`, `full`, `light`, `chrome` or `text`) and `BRAGNAN_INSTALL_HELPERS_BROWSER` (`text`, `light` or
`same`), which the installer writes, are only read when the first account is made.

## How many helpers at once

The assistant decides how many helpers a request needs, within the limits of **Administration → Shared models → Deep research**: the
helpers of one request in all, and those that work at the same time (4 unless changed, 50 at most). The form says how many suit
this server: one for each 2 GB of memory, two for each processor at most, between 2 and 16. It is an estimate; above it, the form
warns and still accepts.

## Features

**Administration → Features** has everything that is on or off for everyone, wherever its switch is: a setting of this page, the
[code sandbox](sandbox.md), or a screen of its own. In the terminal, `bragnan features` shows the list, and
`bragnan features on browser` or `off` changes it.

The variable of a feature, such as `BRAGNAN_FEATURE_OPENAI_API=on`, decides for good. `BRAGNAN_INSTALL_FEATURES`, which the
installer writes (`--features browser,workshop`, `--no-features wake_phrase`), is only read when the first account is made: the
names of those that are on, or off with a dash, such as `browser,-wake_phrase`.

## The home screen

How the home screen is arranged for who chose nothing is in **Administration → Instance → Home screen**.
`BRAGNAN_INSTALL_LAYOUT`, which the installer writes (`--layout classic`), is only read when the first account is made.

## Science kits

Which [science kits](kits.md) the workshop has is in **Administration → Science kits**. `BRAGNAN_INSTALL_KITS`
(names separated by commas, such as `data,maths`), which the installer writes, is only read when the first
account is created.

## What stays on the server

These are needed before Bragnan can read its database, or decide what is trusted to run on the
machine. An administrator's account in the app must not be enough to change them:

- the database, the vault's master key, the mode, the public address and the addresses the services
  listen on;
- the [code sandbox](sandbox.md) (gVisor, its images, the engine's socket, its token, the sites it allows at most;
  its limits are in the app), the [voice service](voice.md), the
  [local models service](local-models.md), the antivirus and the
  [manager](manager.md), which run beside Bragnan;
- the release list updates come from and the key it is signed with ([Updates](updates.md));
- unsigned apps (`BRAGNAN_APPS_ALLOW_UNSIGNED`), and the registry this instance serves.

## When a hosting service runs this Bragnan

Single sign-on, limits and network settings then belong to that service, which answers for the
space, the load and its own network. The app shows them without letting anyone change them.

## When something goes wrong

- **A setting was refused.** The message is under the field. "The service did not answer" means
  nothing was saved: try again.
- **Nobody can sign in after a change of single sign-on.** Signing in with a password still works. If
  no administrator has one, set the `BRAGNAN_OIDC_*`, `BRAGNAN_SAML_*` or `BRAGNAN_LDAP_*` variables on the server: they win.
- **The vault's key was lost.** Saved secrets cannot be read any more; the settings that need them are
  left out, the log says which, and Bragnan starts. Enter them again.
