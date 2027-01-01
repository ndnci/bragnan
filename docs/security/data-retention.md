# Data retention

This page lists what Bragnan keeps, for how long, and what deletes it. All data stays in your own
PostgreSQL database and storage directory. Bragnan sends nothing elsewhere unless you connect a
remote provider, with one exception that it asks about first: [the count of
installations](../operations/install-count.md), a random number and the version, once a week and after each update.

Automatic deletions run in the worker's `maintenance.purge` job. The job is idempotent: it only
deletes rows older than a fixed age. The retention periods are constants in
`crates/worker/src/maintenance.rs`.

## Deleted automatically

| Data | Kept for | Notes |
|---|---|---|
| Sessions, once revoked or expired | 30 days after revocation or expiry | Kept so you can review recent sign-ins. |
| API tokens, once revoked or expired | 30 days after revocation or expiry | Only a hash of the token is stored. |
| Bootstrap tokens | Until used, or 1 day after expiry | Single use. |
| What fills the disk of the server (`server_disk_readings`) | 90 days, one reading a day; deleted by the reading itself | Sizes only: no name of a file nor of a person. |
| Documents from a folder kept in the memory (`memory_folders`, `memory_folder_files`) | Until a day after their file left the folder, or until the person forgets them | When the person removes the folder, they say whether its documents stay. The list of its files goes with it, and with the drive. |
| What was found in the conversations of the day (`memory_finds`), and when each memory was last read again and tidied (`memory_nights`) | Finds until 180 days after the answer; the dates as long as the account | Deleted with the message it quotes, and with the memory it became. What the model answered is erased as soon as it was used. |
| What the look over the memory proposes (`memory_tidy`, `memory_tidy_seen`) | Until 180 days after the answer | Deleted with any of the memories it is about. The memories put together stay behind the one that took their place, and are forgotten with it. |
| Address books (`contact_accounts`, `contacts`) | Until the person removes the address book, or until a contact leaves it at the service | A copy for the person alone, without photos nor notes. App passwords are encrypted. |
| Bank accounts (`bank_sources`, `bank_accounts`, `bank_lines`) and the key of Enable Banking (`bank_keys`) | Until the person removes the bank, or forgets the key | For the person alone. Only the last four characters of an account number, never the file of a statement. The key and the access of SimpleFIN are encrypted. |
| Health data (`health_days`) | Until the person deletes it | For the person alone. One line for each day and each kind of phone: sums and averages, never the measures nor a place. |
| Names written in notes, and former names of files (`note_links`, `note_names`) | Until their version, or their file, is deleted for good | Names only, never the text around them. |
| Comments beside files (`file_comments`) | Until their author deletes them, or the file is deleted for good | Read by everyone who reads the file. When an account is deleted, its comments stay without a name. |
| What is being written in a file by several people (`file_rooms`, `file_room_changes`) | 1 day after the last change when all is saved, 30 days when something is not | Text of the file, kept as its editors send it, for those who may change the file. Where the cursors are is never kept. |
| Changes proposed for automations (`automation_proposals`) | Until their automation is deleted | What would change, before and after, why, and the person's answer. |
| Goals (`goals`, `goal_turns`) | Until the person deletes them, or deletes their conversation | What is to be reached, how many turns were used, and what each check said. The turns themselves are requests of the conversation. |
| Finished background jobs (`succeeded`, `cancelled`) | 14 days | Failed and dead jobs stay until an administrator retries or removes them, so errors stay visible. |
| Budget holds left by interrupted runs | Until they expire | A hold never blocks spending for longer than its expiry. |
| Requests, with their messages, steps, events, approvals and notifications | Until the person deletes them (ADR-0119): at once, for good | From the menu of a message, the terminal or the assistant, which shows the list and asks. Files and tasks made, memories and what it cost stay. A backup made before holds them until it is removed. |
| **Private conversations** (ADR-0118), with their messages, requests, steps, events, approvals and notifications | 24 hours after the last message; 1 hour, 7 or 30 days when administrators choose so; or until the person deletes them | Only in the cards beside the sphere (each person, or administrators for everyone, can hide them there); never routed, learned from or embedded. What they cost stays, without the request. Files attached or made stay in Files, and a backup made meanwhile holds them until it is removed. |
| Messages written in **private mode**, with the requests they started, their steps and events | 1 day | Never routed to a topic, never learned from and never embedded. They are kept for a day only so the conversation stays readable. |
| Vectors of a previous embedding model | Until the new model covers everything | Deleted when the switch completes (see ADR-0011). |
| Notifications | 90 days after being read; 365 days if never read | Users can remove one at any time from the inbox. |
| Notification deliveries (email/push status) | Deleted with their notification | Status and a short reason code, and for each device its name, whether it took the message and the status the service answered; no content. |
| Skills: their last 50 texts, the changes proposed, and which requests followed them | Deleted with the skill | Nothing is counted in private mode, and such requests are never looked back at. |
| Linked chats (every chat app) | Until the person unlinks (in the app or with `/unlink`) or is deleted | The chat ID, the name the app shows and the time of the last message; no message content. Linking and unlinking are audited. |
| Notification destinations (ntfy, Gotify, Pushover, webhooks) | Until the person stops them or is deleted | The topic, token, key or address (with its signing secret) the person gave, sealed with the instance's key, and the few characters shown to them. |
| Chat link codes | One day after they expire | Only a hash of the code. |
| Files sent in a chat, before their request starts | A few seconds; one day when the worker could not finish | The words, and where the app has each file; never its content. Pictures and files are then in Files, until the person deletes them; the recording of a voice message is not kept, only its words, like a typed message. |
| Chat updates already handled | 7 days | App and update ID only, to handle retries once. |
| MCP servers | Until the person removes them or is deleted | Name, address or program and arguments, the accepted and pending tool definitions, the last check's status; the token or the program's variables are sealed (only the variables' names in clear). Adding, changes and removal are audited. A program's sandbox container is removed after each call. |
| OAuth connections | Until the person disconnects them, removes what uses them or is deleted | Service, account name, endpoints, scopes asked and granted, status and times; access and refresh tokens are sealed. Adding, renewal and removal are audited; tokens are revoked at the service on removal when it offers revocation. |
| OAuth sign-ins in progress | Ten minutes; deleted by the maintenance job once finished or expired | A hash of the state, what the sign-in is for, the sealed PKCE verifier. |
| Web Push subscriptions | Until the browser unsubscribes, the user removes the device or signs out, or the push service reports it gone | The endpoint is never shown back, only its host and a truncated hash that lets a browser recognize itself. |
| Outgoing email account (`instance_mail`) | Until an administrator removes or replaces it | Server, user name, sender and a password sealed by the vault, never shown back. |
| Phone push tokens (`mobile_push_tokens`) | Tied to the phone's session: deleted when the phone is signed out, forgotten, revoked from Devices or its session expires, when notifications are turned off on the phone, or when Expo reports the token gone | Pushes carry no content: a generic localized line, the instance id and the notification id. The phone fetches the notification from the instance. |
| Clips shared from the browser extension | Ordinary files in "From the browser": kept until the person deletes them, then the trash rules apply | The note holds the page address, title, selection and text the person chose; a screenshot only when they asked for one. The audit log keeps the site's host only. |
| Browser extension tokens | In the browser profile until the extension forgets the instance, the session is revoked in Devices or it expires | Single-use refresh tokens; nothing else about the person is stored by the extension. |
| Instance keys (VAPID) | For the life of the instance | Sealed by the vault, re-wrapped on key rotation. |
| Task reminders | Kept on the task once delivered | Removed with the task, or by the person who set them. |
| Automation events (`app_events`) | 7 days after being processed | Identifiers and task fields used by filters only (priority, list, assignee); no titles. |
| Webhook replay digests | 3 days | A hash of what makes each accepted call unique (its signature, or its number), so that one sent again starts nothing. |
| Last calls of a webhook (`webhook_deliveries`) | The last 20 of each automation; deleted with it | When, what the service calls the event, the size, accepted or refused and why. Never what the call said. |
| Calls by a former main domain (`other_domain_calls`) | Until the domain is removed | A word for what called (a chat app, GitHub, devices), the domain, the first and the last time. Never who, nor what was said. |
| Files and folders in the trash | `BRAGNAN_TRASH_DAYS` (30 days by default) | Then deleted for good with every version, by the worker's `files.purge` job. |
| Stored bytes of deleted versions | Until the next `files.purge` run (15 minutes) | Queued by the database when a version is deleted, then removed from the store, with retries. |
| The run's browser session (`browser_sessions`) | While the browser runs; removed when it closes or is found gone, and with the run | The controller's session ID and who drives the page. The browser itself (pages, profile) is gone with its container: the end of the request, five idle minutes, thirty at most. |
| Pictures of the live view | Not kept | Sent to the person's screen only. What the person types in the live view is never logged or stored. |
| What was asked of a person's computer (ADR-0144) | 90 days | The kind of order, its paths, its program or the button it presses, when, and how it ended. What the order and its answer held is deleted as soon as the assistant has it. The computer keeps a journal of its own. |
| The last picture of a person's screen (ADR-0147) | Until the request ends. Given to nobody after 20 minutes, and deleted within the five minutes that follow | One per request, in a table that neither the logs of the database nor a backup hold. Deleted by a trigger when the request ends, and by a job every five minutes when it waits for too long. |
| What sites leave in the assistant's browser (`browser_sites`) | 90 days after the site's last use; at once with **Forget**, **Forget all** or by turning it off | Cookies and local storage, sealed by the vault, one row per person and site; only the name of the site and its last use are shown. 200 sites per person. None of a private request. Turning it on or off and forgetting are audited. |
| Browser recordings (pictures of the assistant's browser steps) | Off by default; when the person turns them on, the days they choose (1 to 365, 30 by default) | Files in their "Browser recordings" folder, deleted for good (not to the trash) by `files.purge` past that time, or at once with *Delete all pictures*. At most 100 per request; none while the person drives the browser or while a password field holds something. Choosing and deleting are audited. |
| Voice recordings and text read aloud | Not kept | Passed to the voice service or the chosen provider and dropped once answered; never logged. In the browser mode they never reach the server (the browser may send them to its vendor). |
| Voice settings (`voice_settings`) | Until the person changes them or is deleted | What writes your speech down and what reads to you, each with its provider and model; voice, rate and the two reading switches; no audio. |
| The phrase that wakes Bragnan (`wake_phrases`) | Until the person forgets it or is deleted | The phrase, its sounds as the engine writes them, how easily it wakes; no audio. Whether a device listens is kept in its browser. |
| Models and voices of the voice service | Until an administrator removes them | Catalog files only (speech-to-text models and voices), checked against their SHA-256; installing and removing are audited. |
| Terminals of the server ([ADR-0263](../architecture/adr/0263-a-terminal-of-the-server-in-administration.md)) | While they are open, in the memory of the manager | The last 256 KB shown, for a screen that comes back; what is typed is kept nowhere. The audit log and `manager/terminal.log` on the server keep who opened one and when. The key of the codes is in `manager/terminal.json`, for the manager alone, until `install.sh terminal off`; it is not in the backups. |
| Share links | Until their file is deleted | Expired and revoked links stop working at once; only a hash of the token is stored. |
| Links to answers, each with its copy of what it shows (`answer_links`) | Until they are stopped or expire (90 days at most), the request is deleted, or the account is deactivated | A request that is deleted leaves the copy of its whole conversation too. One that expired opens nothing at once and is deleted by the daily purge. Only a hash of the token is stored, and how many times it was opened, never by whom. |
| Pages of apps on the web, each with its copy (`public_apps`) | Until they are taken off, or the app is uninstalled | Nothing opens while the feature is off, the account is deactivated or its role may not share by link. The password is stored as an Argon2id hash. How many times a page was opened is counted, never by whom. |
| Pages on the web, each with its copy (`public_pages`) | Until they are taken off, their day passes, or the page is deleted | Nothing opens while the feature is off, the account is deactivated or its role may not share by link. The copy never holds what a person has, such as emails or tasks. The password is stored as an Argon2id hash. How many times a page was opened is counted, never by whom. |
| The picture behind a page (`page_pictures`), a light copy of a file, or the name of a photo that comes with Bragnan | Until it is taken off, the page is deleted, or its file is deleted for good; nobody sees it while the file is in the trash | Seen by whoever sees the page. What the file carried besides the picture, such as where a photo was taken, is not in the copy. |
| What a page was before each change (`page_versions`), with the words of its widgets and what was ticked in them | The last 30 versions of each page, and none longer than 90 days after its change; all of them go with the page | Seen by its owner. Somebody who may change the page sees only the versions before their own changes. |
| Conversations of a shared space (`space_threads`) | Until somebody who may delete them does, or the space is deleted; what each person wrote then goes within the hours that private requests are kept | Each member writes in a conversation of their own, which only they can open. The others read what was asked, by whom, the answer and the names of the files, as long as they are in the space. What a person wrote goes with their account. |
| What each person read of them (`space_thread_marks`) | Goes with the conversation, or with the account | When they last read it, and whether they are told of what is written. |
| Who a page is shared with (`page_shares`) | Until its owner stops, one of them leaves the space they had in common, or the page is deleted | Only the owner sees the whole list. |
| Instance keys (URL signing) | For the life of the instance | Sealed by the vault, re-wrapped on key rotation. |

## Kept until you delete them

| Data | How to delete it |
|---|---|
| Conversations, messages, runs and their events | Forgetting a topic with its messages removes them. Deleting a whole conversation from the history view is planned (W-*); until then, deleting the user removes everything. |
| What was asked of a service that creates (`media_jobs`) | With its run. | The kind, the model, the service's reference for the task and the ids of the files; neither the description nor a key. The files themselves follow the rules of Files. The service keeps what was sent to it by its own rules. |
| What finds the conversation of a program that uses the [address for other programs](../operations/openai-address.md) (`conversations.program_history`) | With its conversation. | A SHA-256 of what the person wrote in it so far, never its words. The conversation itself is an ordinary one. |
| Memories, with their versions and provenance | **Memory → Memories → Forget** on one item, the agent's `forget_memory` tool (it needs your approval), or **Forget everything**, which requires a typed confirmation. |
| Instructions of a topic or of a shared space (`topic_guidance`, `space_guidance`) | Go with the topic or the space; an empty text removes them. |
| Topics (contexts) | **Memory → Topics → Forget** keeps the messages; the API (`with_messages`) can delete them too. |
| Documents and notes (original file, text, passages, vectors) | **Memory → Documents → Forget**. |
| People cards, entities and relations | **Memory → People / Graph**. Forgetting a memory or a document also removes the entities and relations that only it created. |
| Tasks, with their subtasks, links, reminders and history | **Tasks → a task → Delete** (subtasks go with it), or the agent's `delete_task` tool (it needs your approval). Deleting a list keeps its tasks: they go back to the inbox. A deletion leaves an entry in the audit log with the task's id and how many tasks were removed, never their titles. |
| Files, with their versions, tags, favorites and share links | **Files → Move to trash**, then **Delete for good** or **Empty the trash**. Deleting a file for good leaves an audit entry with its id, never its name. |
| Storage backends and their credentials | **Administration → File storage → Remove** (administrators; only when not in use and empty). |
| Automations, with their run history | **Automations → Delete** removes an automation, its runs and its webhook secret. Runs keep a reason code, the cost and links to the task or agent run they produced; webhook bodies live only in the run's input. |
| Usage records (tokens and costs) | Kept call by call for `BRAGNAN_USAGE_DETAIL_DAYS` (90 days by default, at least 62), then rolled up into one line per day, person, agent and model; the detailed calls are deleted. Daily totals are kept for budgets and statistics. Both are deleted with the user. |
| App drafts (`app_drafts`) written by the assistant, with their last build | The draft's page in **Apps** (*Your draft* → Delete), or deleting the user. At most 20 per person. |
| Draft versions installed for yourself (private packages) | Each new draft install removes the older draft versions no installation uses (nor keeps for rollback); the rest go with the user. |
| Your publisher key (`app_publisher_keys`) | Kept so your later submissions are signed by the same key; deleted with the user. Its private half is sealed by the vault, re-wrapped on key rotation; its creation is audited. |
| Vault secrets and model providers | **My Bragnan → Models** removes a provider and its key. Deleting a secret removes its encrypted value; the Vault panel lists and deletes secrets. |

Forgetting is done in a single transaction. It removes every version of a memory, its vectors and
everything derived from it, and marks the summaries that covered it as stale. A **tombstone**
stores only a hash of the content (never the text), so the same statement is not learned again from
other material. If you add the statement back yourself, the tombstone is cleared.

## Kept by design

- **Audit log.** Security-relevant actions (sign-ins, role changes, settings, approvals and
  embedding changes) are kept so administrators can investigate them. Entries hold identifiers and
  action names, never secrets or message content.
- **Backups.** Your backups follow your own backup policy. Data you forget in Bragnan stays in older
  backups until those backups expire.

- **Traces**, when an administrator [sends them to a tracking tool](../operations/traces.md). That tool keeps them for as long as it is set to: no words, but
  when each request ran, with which tools and models. Deleting a request here does not delete its trace there.

## Secrets

Secrets never appear in logs, prompts, URLs or embeddings:
- Vault values are encrypted (ADR-0006) and reach tools only through the secret broker.
- Memory refuses content that looks like a credential.
- Webhook secrets are sealed by the vault and shown once; the agent cannot create automations that
  contain credential-looking text.
- In document passages, credential-looking lines are masked before embedding and before a passage
  reaches a model or an event.
