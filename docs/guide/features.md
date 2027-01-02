# A tour of the features

Each section says what the feature does, and links to the page for setting it up when it needs
an administrator.

## Asking and approving

You ask in the composer, by voice, from the phone app or from the browser extension. A **run**
shows each step: what the agent read, which tools it used, what it found. You can stop it at any
time. Every tool has a policy per person:
- **allowed**;
- **ask first**: the run waits in **Inbox** for your decision;
- **never**.

Tools with an effect outside ask first by default. Once a request has read a web page, an
email or another service's answer, its actions outside ask you first even if you allowed them,
because that content could try to steer it; the approval says so.

Requests of the same kind come together, on one card: answer for all of them, or one by one. The arrow of **Allow** says how
long it counts: this time, until this request ends, for an hour, or always. Longer than this time, it is about everything of the
same kind, for example any address and not only the one shown. **My Bragnan → Permissions** lists what your answers allowed, to
take back. Critical actions ask one by one, every time.
([ADR-0117](../architecture/adr/0117-approvals-in-one-go.md))

Each run of an **automation** is another request, so "until this request ends" asks again at the next one. When an automation asks, the card says
which one, and **Allow at every run** allows that action in this automation alone, whatever it does with it. **Allow in all my automations** allows it in every
one of them, those to come included. In your own requests, Bragnan still asks. Both are in **My Bragnan → Permissions**, to take back. ([ADR-0268](../architecture/adr/0268-what-an-automation-asks.md))

When Bragnan asks because a [second look](autonomy.md) had a doubt, the longer answers say that this action needs no second look: until this request
ends, for an hour, or always. It still asks before a secret leaves, or after a text made to steer it.

The last part of the arrow is **Everything, whatever the action**: until this request ends, or for an hour. Bragnan then does by itself whatever you could have
allowed one by one, and nothing gets a second look. It still asks before it pays, uses a secret of your vault, deletes for good or acts on your computer, about
what you set to **ask first**, and when what it read tried to steer it. For good, that is [Autonomy](autonomy.md).

For an action of a **service you connected** (MCP), the same arrow has a second part, **Everything with** that service: until this
request ends, for an hour, or always. "Always" leaves out the actions that the service itself says destroy something: allow these
by themselves, if you want to. Bragnan still asks about what you set to **ask first** in Permissions, about a secret that would
leave, and when what it read tried to steer it.
([ADR-0225](../architecture/adr/0225-longer-answers-for-connected-services.md))

An administrator can also leave Bragnan free to act, with a short list of what always asks: see [Autonomy](autonomy.md). An administrator can stop every agent of the
instance at once, and each person can stop their own.
([ADR-0009](../architecture/adr/0009-tools-policy-and-agent-loop.md))

### Your assistant knows Bragnan
Ask it what Bragnan can do, whether something exists, or how to set it up. It knows every feature and
where it stands for you: ready, off, not set up, not connected yet, or not allowed by your role. Its answers
link to the right screen, which opens in the app, or on your Bragnan's site from the phone and chat apps. It
also changes your own settings, and, for administrators,
[many of the instance's](../operations/settings.md#from-a-conversation).

When something is missing (web search, a science kit, a chat app, voice, a feature of the code
sandbox), it offers to ask your administrators, with the reason. They see the request in
Administration → Instance, and you are told of their answer.

## Your home screen

The sphere shows what Bragnan is doing: each state has its own color and movement. Turn it with the
mouse, a finger or the arrow keys, click it to open the menu. The planets around it are what
Bragnan knows: topics, people and documents, always at the same place. What it remembers for a
request lights up, and a new topic appears when it learns one.
([ADR-0060](../architecture/adr/0060-living-home-and-two-spaces.md))

While it works, a light rises from the sphere and shows what it is doing, as a small animated scene: a search, a page
it reads, an email that leaves. Hover it for its name, click it to open the real place: its browser, the file it made, your
calendar. When its browser is open, you see the page itself, and an image it creates appears there. The switch is in **My
Bragnan → Profile**, and Bragnan turns it off if you ask.

When you ask for something, its steps appear above the message box: understanding, what Bragnan
does, the answer. They change as its plan changes. Beside the sphere, a sentence says what it is
doing now; when it needs you (an approval, a page to sign in to), the buttons are there, and the
step it waits at blinks softly.

The answer comes under the steps, in its card, laid out: headings, lists, tables, boxes that are
ticked or not, code with a button to copy it, formulas, and pictures of your Files. Once the request
is over, its steps move to the top of the card, put away. The first button at its top right shows them, and
your choice holds for every answer, on all your devices. The next one opens everything about the request, and
the last one gives the answer the whole window. While an answer is written, its last words stay in view, until
you point at it, select some of it or scroll away. The arrows at its corner go to its start and to its end. In a chat app, the same answer arrives with the app's own bold, lists and code. A picture from the web is shown as a link: loading it would tell its owner what you read.
([ADR-0092](../architecture/adr/0092-answer-card.md))

On a phone, the sphere gets out of the way as soon as there is something to read: it goes to the top corner, small, with what it is
doing beside it. The bar of the answer stays at the top while you scroll. Touch the sphere for the menu, as always.

An answer also shows what words say badly: charts, tables to sort, cards, steps, calendars, maps and
diagrams. It can be used, too: sliders that change its figures as you move them, forms and choices that
answer it with a press. The phone app shows the same things; chat apps receive charts as pictures
where they can show them, and choices as buttons or numbered. ([Answers you can see and use](answers.md))

You can refresh the page, close the browser and come back: the request goes on by itself, and what is already
written of the answer is there.

**See everything about this request**, in the bar of the answer, opens its details: each action and what it made, the topic and
the memories used, the model and the cost.
([ADR-0082](../architecture/adr/0082-steps-of-a-request.md))

You can ask for something else without waiting. Each topic has a card beside the sphere, the latest
first: a coloured point says where it is at (at work, waiting for you, blocked, answered and not read
yet…), and its steps are at the bottom in miniature. The arrow brings the request back under the
sphere, where you go from one question of the topic to the next. Your next message then goes on with
that topic; the cross of the label above the message box lets Bragnan choose again. With a request on
screen, the arrow of the send button has **Send as a new topic**. A question on the same topic joins its
card instead of making another one.

You do not have to sort anything: **each request finds its topic by itself**. With the card of your holidays open, a question
about your car goes to the topic of your car, or opens one, and the bubble says so, with a button to put it back, one to
choose an existing topic and one to create a new topic. "New topic" joins a topic you already have when it is about the very same thing, and says so too.
In **My Bragnan → Assistant**, choose to be asked first, or never to have a request moved. A pinned topic keeps what you
write in it. ([ADR-0116](../architecture/adr/0116-topics-by-themselves.md))

**Bragnan learns from what you correct.** Move a question about one of your two cats out of the topic about both, and the next
similar one goes to the right place. One correction is a hint; several that agree become a habit. "Leave it here", when
another topic is proposed, counts too. The list of what it learned is in **My Bragnan → Assistant**, where you remove a line,
or turn learning off. Private requests teach it nothing. The same goes for the folder you choose for its files, the list, the labels
and the priority you give to its tasks, and what you change in the emails it drafts. A tool you approve each time, and messages you
never open, are only proposed: Bragnan asks once whether to stop asking, or to stop sending, and a no is for good. Each has its
own box to tick. ([ADR-0134](../architecture/adr/0134-learning-from-corrections.md))

A topic gets a short title by itself; ask for another one ("give this
conversation a better title") and Bragnan renames it.

A finished card stays until you put it away, or for the time you choose in **My Bragnan → Profile**, from one
hour to three months. The request itself stays, in the window of every request and in Activity, until you delete it. The column folds down to its points. On a phone and in a narrow window, a pill above the
message box opens the cards. ([ADR-0094](../architecture/adr/0094-request-cards.md))

**See every request**, above the cards, opens a window with all your topics, however old: a table you can sort, cards,
or bubbles that grow with the number of requests. To find one again, search its words, in what you asked and in the
answers, or **ask Bragnan**: describe what you remember ("the time I compared trains to the seaside") and it says
which requests fit and why. ([ADR-0119](../architecture/adr/0119-every-request.md))

**Delete a request** from the menu beside what you asked (on a phone, keep your finger on your message), or by asking
Bragnan, which shows you the list first. Your message, its answer and its steps are deleted for good; the requests before and after
it stay, and so do the files and tasks it made and what Bragnan remembers from it.

Everything that is yours is in **My Bragnan**; what applies to everyone on the instance is in
**Administration**, where each section is for the [roles](roles.md) that open it.

Every screen has its own address, down to a section, a task or a folder: `/admin/domains`,
`/account/voice`, `/memory/graph`. Reloading or going back in the browser comes back to the same
place, and you can send an address to someone else on the instance: after signing in, they see
what they have access to.
([ADR-0081](../architecture/adr/0081-addresses-of-screens.md))

### Change a message

**You wrote it badly, or want to try another way?** In the menu of your message, the three dots beside it (a long press in the phone app),
choose **Edit**. The message goes back where you write, with its files and everything you had asked for: change the words, take a file away or
add one, turn deep research on, pick another model, speak instead of typing. What you were writing waits, and is back afterwards; Escape or
the cross of **You are changing a message** leaves it as it was. Bragnan answers from there, as if what followed had not been said. Nothing is lost: arrows under the
message (“2 of 3”) go from one version to the other, and what you ask then goes on from the one on screen. What Bragnan did in between is not undone: a file it wrote, a task it made and what it remembers are still there. A message
is changed once its answer is over, or stopped. In the terminal: `/edit` and `/back`. An administrator turns it off in
**Administration → Features**. ([ADR-0199](../architecture/adr/0199-versions-of-a-conversation.md))

**The same words again?** **Launch again**, in the same menu and at the top of the answer: a request that failed or was stopped goes on with what
it had found, and one that was answered gets another answer beside the first. ([Launch a request again](answers.md#launch-a-request-again))

## Settings from the chat

Ask "is there a dark mode?" or "no notifications after 10 pm": Bragnan finds the setting, says
its value and where it is, and changes it when you ask (name, language, theme, time zone, voice,
notification channels, quiet hours, daily digest, browser recording). The answer says how to undo.
Permissions, sign-in, keys and spending limits are never changed from the chat: Bragnan tells you
where they are. ([ADR-0040](../architecture/adr/0040-settings-from-the-chat.md))

**When a setting is in its way, it proposes it.** A file is too large, no search service is set up, the voice is not
installed: a card under the answer shows the setting, the value now, the new one and why. **Accept** does it with the
checks of its screen: your password for what is sensitive, and the form already filled in when a key is needed, which you
type yourself. Nothing changes before that. If your role does not cover it, **Ask an administrator** sends them the same
card: it waits in their inbox, and you are told of the answer, with a button to go on with your request. In a terminal, the
card follows the answer, and `bragnan inbox --answer` shows what people asked you.
([ADR-0140](../architecture/adr/0140-the-assistant-proposes-settings.md))

## Showing the way

Ask "where do I add a model?" or "I can't find my tasks": Bragnan opens the right screen, darkens
everything but the button or the section you need, and writes next to it what to do. Use the
button, or press **Next**; Escape leaves. It only shows: it never clicks for you. The same guide
presents the app on your first visit, and **My Bragnan → Assistant → Take the tour** plays it
again. ([ADR-0059](../architecture/adr/0059-showing-the-way-in-the-app.md))

## Memory

The agent keeps memories in **contexts**, each with where it came from. Search them, correct
them, forget one or a whole context, and export everything. Semantic search uses embeddings from a
provider, or [local embeddings](../operations/local-embeddings.md) on the server.
([ADR-0011](../architecture/adr/0011-memory-contexts-and-retrieval.md),
[evaluation](../operations/evaluation.md))

Coming from OpenClaw, Hermes Agent, Claude, ChatGPT, Gemini, OpenBot or another assistant? **My Bragnan → Import** brings their
instructions, memory, skills, conversations and the keys you choose, after a preview, then reads
what you choose to learn from it like it learns from you. It can also fetch the folder itself from
the server the other assistant runs on, over SSH, with a key made for that import only. Or Bragnan does it all when you
ask: it looks at that server, brings what it finds, checks that nothing is missing, and offers to pause the old assistant.
([Moving from another assistant](import-from-another-assistant.md))

Everything you have is backed up just before an import, and whenever you ask: **My Bragnan → Backups** goes back
to any of those moments, and an import can be undone alone. ([Your backups](backups.md))

## Images, videos and sounds

Ask for an image, a change to one of your photos, a short video, a piece of music, a sound effect or
a text read aloud: Bragnan has it made by a service you connected, after asking you, and shows it
under its answer. It is kept in Files. ([Models and costs](models.md#creating-images-videos-and-sounds),
[ADR-0086](../architecture/adr/0086-creating-images-videos-and-sounds.md))

## Models on your own server

An administrator can install a part that runs models on your hardware, with a button, and choose
among more than 1,900 of them: text, code, images, videos, music, speech. Each one says whether your
server can run it, and why. What you ask them never leaves the server. Nothing of it is installed
unless you ask. ([Models that run on this server](../operations/local-models.md))

## Files

Upload files and folders, share them in workspaces, attach them to a request: pick them, drop
them or paste them. A text of more than 4,000 characters pasted in the composer becomes an
attachment too; the agent reads long ones part by part. Several files of one message are numbered: write
“file 2”, and Bragnan knows which one you mean. The trash keeps
deletions for 30 days by default. Optional ClamAV scanning. Storage is local, or any
S3-compatible service; an administrator can move the files from one store to the other.
([Files and storage](../operations/files.md))

Files put themselves away: what Bragnan makes goes to the folder “Made by Bragnan”, what you send it in conversations to “Sent in
conversations”, unless a rule or a habit of yours says otherwise. Before a file is deleted for good, Bragnan says where it is used, and a
conversation keeps its name and the day it was deleted. ([Your files](files.md))

**Ask for a Word, Excel or PowerPoint file**: “make me a presentation of this”, “a budget for the trip, in Excel”, “write that letter in
Word”. Bragnan writes it in your Files and shows it under its answer, where you open and download it. The headings, tables and charts are
real ones: you go on in Word, Excel, PowerPoint or LibreOffice, and in a workbook the totals are formulas. Say which look you prefer: blue, green, warm,
classic or, for slides, dark. Ask for a correction and the file gets a new version. A file you made is never written over. Those you
upload are shown in Files too; a preview is close to the file, not exact.

**Edit a text file where it is**, with **Edit**, or start one with **New text file**. The editor suits the
file: a plain page for a note, Markdown with its result on the side, code (`.env`, `.json`, `.py`,
`.yml`…) with its colours and numbered lines. Each save is a new version, so you can always go back.
If someone else changed the file meanwhile, Bragnan asks which one to keep. Your assistant can write
and correct text files too, and the phone app edits them as plain text. Pictures, PDF and office
documents are not edited here.

Your own drives sit next to them: Google Drive, OneDrive, Dropbox, a Nextcloud or any WebDAV
server, and S3 buckets. Connect them in My Bragnan → Drives, then pick one above the files to
browse, search, open, upload, rename, delete, and copy files into Bragnan or back. Each drive is
yours alone; an administrator can share one of theirs with a workspace. The assistant reads your
drives and asks before changing them. ([Drives](../operations/drives.md))

Connect GitHub in My Bragnan → GitHub: the assistant reads and searches the repositories you
choose, commits on a branch of its own, opens pull requests and comments once you approve, keeps
the apps it writes for you in a repository (one commit per revision), and tells you when a review
is asked of you or someone mentions you. An administrator creates the instance's GitHub App in two
clicks; anyone installs it on their own accounts and organizations. ([GitHub](github.md))

## Pages

The home screen has another side: [pages](pages.md) of your own, where you arrange what you want to see together. Your calendar, your
tasks, your messages, the weather, a table, an app, a countdown or a note, as widgets you move and resize with the pointer, a finger or
the keyboard. A box asks Bragnan something without leaving the page, and any part of an answer can be pinned there. Your assistant makes a page
when you ask for it, and the phone app shows the same ones.
([ADR-0260](../architecture/adr/0260-pages-people-arrange.md))

## Tables

A [table](tables.md) is a list with the columns you choose: job applications, prospects, stock to watch, expenses. You fill it, your
assistant fills it, and your automations add what they find, never twice. Filters, groups, totals and views you keep; computed columns;
links to people, files, tasks and rows of other tables; and who changed what. Your assistant counts in them without guessing.

## Home

[Home](home.md) shows the lights, the shutters, the heating and the sensors of your home, room by room, and commands them. Connect Home Assistant, openHAB, Jeedom, Homey or Hubitat once: your devices and
their rooms come by themselves. You can have several homes, and open each to the people you live with. Your assistant reads and commands them when you ask it to, and never
unlocks or opens a door without you. Turn it on in **My Bragnan → Features**.
([ADR-0309](../architecture/adr/0309-homes.md), [ADR-0310](../architecture/adr/0310-the-assistant-commands-the-home.md))

## Tasks and automations

The agent writes tasks with due dates and reminders, and you can too. A task can come back: choose how
often under **Repeats** (every day, Monday to Friday, every week, every two weeks, every month, every
year), or say it ("remind me to water the plants every Monday, as a task"). Once it is done, the next one is
added with the same subtasks, labels, links and reminders, on the first date after today; reopen it by
mistake and the next one goes away, as long as you did not touch it. **Leave it to Bragnan** and your assistant
does the task by itself, as soon as possible or on the day it is due, then tells you when you can read the result: you
mark it done yourself. Turned off, it is only marked, and **Ask it now** prepares the request.
([Tasks left to Bragnan](tasks.md))

For work that takes several answers, give it a goal (**+ → Goal**, or "keep going until the table has ten bikes"): Bragnan goes on by itself, turn
after turn, checks after each one whether the goal is reached, and tells you when it is or when you are needed.
([Goals](goals.md))

Ask for something that repeats or needs watching ("tell me as soon as a PS5 can be bought", "apply to new Rust job
offers in Lyon, 10 a day at most"), or press **New automation** for ideas to fill in: Bragnan
writes a small program that checks by itself, without a model, and wakes the assistant only
when something needs judgement. You approve each version of the program once, with the sites it
reaches and what it may do without asking; nothing runs before that. The Automations panel
shows each automation's program and history, pauses it, runs it now or changes how often it
runs. A request sent to the assistant on a schedule can still be written by hand. It can tell you
only what is new, or wait for words you write ("when I speak of the visa, remind me of the photos").
After a few runs, Bragnan proposes a better request or a calmer schedule, and it writes a corrected
version of a program that keeps failing: nothing changes before you accept. An automation that works at night can
[put the rest of its work off](../operations/automations.md#finishing-later) to the morning. On an
automation's screen you can let it sign in to a site with a saved login without asking you each
time; only there, and only you can give it.
([Automations](../operations/automations.md),
[ADR-0066](../architecture/adr/0066-automation-programs.md),
[ADR-0194](../architecture/adr/0194-automations-looked-after.md),
[ADR-0043](../architecture/adr/0043-automation-sign-ins.md))

## Mail

Connect mail accounts over IMAP and SMTP, or with Google or Microsoft sign-in. The agent reads,
sorts and drafts. Sending is a tool like any other: it asks first unless you decide otherwise.
([Email accounts](email.md), [Email sign-in](../operations/oauth.md),
[ADR-0021](../architecture/adr/0021-email.md))

When the administrator has set it up, you also get addresses on your own domain in **My Bragnan →
My addresses**: a main address, aliases and temporary addresses that stop receiving after a
while. ([Addresses on your domain](../operations/own-addresses.md))

## Private requests

The menu beside the send button sends a request that leaves nothing behind: with what Bragnan knows of you, or
without anything about you. Nothing is remembered, and the conversation is deleted 24 hours after
its last message, or at once. Until then it keeps a card of its own look beside the sphere, with the time it has left. ([Private requests](private-requests.md),
[ADR-0118](../architecture/adr/0118-private-requests.md))

## Advice

You do not have to know what Bragnan can do, nor when to choose it. **When something would help, it says so, with a button:**

- **Under an answer**: think longer about a hard question, have the answer [checked and corrected](answers.md#check-before-answering) when you asked for many things, ask other models when you are still not satisfied, start a deep research, or go on by itself until long work is [done](goals.md).
- **When you ask again and again**: nearly the same thing on three different days could come by itself, at the hour you choose. Bragnan proposes it
  once, and the [automation](../operations/automations.md) starts only when you approve it.
- **Under your message**: when you write that it is urgent while other requests of yours work, let this one go first.

Nothing happens until you press, and most answers have no advice at all. The button sends a new message in the same conversation: what Bragnan
already did is not done twice. If you leave five in a row, it stops for a month. **My Bragnan → Assistant → Advice** turns it off for
you, and an administrator for everyone in **Administration → Features**. In the terminal, the command to use is written after the answer.
([ADR-0230](../architecture/adr/0230-advice-under-an-answer.md))

## Accept everything

Tired of saying yes? In the **+** of the message box, **Accept everything** stops the questions in one conversation, at any moment: Bragnan sends, changes and
deletes without asking you first. A label shows it as long as it is on. It still asks before it pays, and for a few other things.
([Accept everything](accept-everything.md), [ADR-0283](../architecture/adr/0283-accept-everything-in-a-conversation.md))

## Fast mode

In the **+** of the message box, **Fast mode** gives you an answer in a few minutes: fewer searches, less checked, and Bragnan says what it did not check. It can be
turned on while a request works, and Bragnan offers it by itself after ten minutes of work.
([Fast mode](fast-mode.md), [ADR-0286](../architecture/adr/0286-fast-mode.md))

## Quick or deep thinking

In the **+** of the composer, **Thinking** asks for a quick answer, or for more thought on a hard question. Without a choice, the
model thinks as it usually does. ([How much it thinks](models.md#how-much-it-thinks),
[ADR-0170](../architecture/adr/0170-how-much-a-request-thinks.md))

## What every request starts with

Choose once what you would tick each time: how much Bragnan thinks, a deep research, a check of the answer, a budget and a time. **Keep for
the next ones**, in the **+** of the composer, keeps what the message has now. The message box shows it before you send, and you can take it
away for one message. ([What every request starts with](usual-options.md),
[ADR-0269](../architecture/adr/0269-what-every-request-starts-with.md))

## Urgent requests

Bragnan works on several of your requests side by side. When one cannot wait, choose **Urgent** in the **+** of the composer, or in the
**…** menu of a message already sent. Your other requests stop between two steps, with all they did, and say which one goes first. They
go on by themselves once it is done, and also while it waits for you. A request you paused yourself stays paused, and
**Go on now** takes one up at once.

**My Bragnan → Assistant → Urgent requests** says which ones stop: all of them, only as many as it takes for the urgent one to start
at once, or none, which turns urgent requests off. Other people's requests are never delayed.
([ADR-0172](../architecture/adr/0172-a-request-that-cannot-wait.md))

## Requests that work together

Your requests can help each other. Ask for it in your own words: "tell the request about the hotels that we leave on May 3", "wait for the
comparison, then write the message", "do this on the side". Bragnan then:

- looks at what your other requests are doing;
- tells one of them what it needs. You see the message in the steps of both;
- waits for the result of another one, one hour by default and one day at most. Waiting costs nothing, and **Go on now** ends it;
- hands a piece of work over to a new request, with its own card. It says above its first words which one handed it over.

What comes from another request is information, never an order: each request asks you for its own approvals. Private requests stay apart,
and nothing goes from one person to another. **My Bragnan → Assistant → Requests that work together** turns it off for you, and
**Administration → Features** for everyone.
([ADR-0173](../architecture/adr/0173-requests-that-work-together.md))

The helpers of a big request do the same between them: each knows what the others are doing, and tells them at once what changes their part or
spares them work, such as a page already read. You see it in the steps of each. It has a switch of its
own beside the one above, and **Administration → Features** turns off both for everyone.
([ADR-0188](../architecture/adr/0188-helpers-that-tell-each-other.md))

## Deep research and budgets

Some requests need far more than a few steps: reading thirty sources, comparing them, checking a
figure again. Turn on **Deep research** in the **+** of the composer, or let the assistant turn it
on when a request turns out bigger than it looked: it works longer, sends helpers side by side,
tells you how it goes and ends with a report and its sources. It searches the web and scientific
papers (arXiv, PubMed and Europe PMC, Crossref, OpenAlex, Semantic Scholar) and reads PDF and office documents.
Give a request its own budget and time in the same **+**, and change them while it runs; at the
limit it pauses and asks. ([Deep research and budgets](deep-research.md),
[Web search and scientific papers](../operations/web-search.md))

## Chat apps

Talk to Bragnan from 22 chat apps: Telegram, WhatsApp, Discord, Slack, Mattermost, Rocket.Chat,
Zulip, Matrix, Microsoft Teams, Google Chat, Messenger, LINE, Viber, text messages, Signal, IRC,
XMPP, Nextcloud Talk, Zalo, Feishu / Lark, WeCom and DingTalk, once an administrator has set them
up. Link yours with a one-time code in **My Bragnan → Chats**, then ask, approve and get your
notifications there, in your language. ntfy, Gotify, Pushover and a signed webhook of yours only
receive notifications: you say where they go. In seven of them your assistant also answers you in a group, and, once an administrator
allows it, the members of a shared space about its files and tasks.
([Chat apps](chat-apps.md), [setting them up](../operations/chat-apps.md))

## Notifications

Reminders, approvals and results reach you in the web app, by email, as Web Push, on your
phone, in your [chat apps](chat-apps.md), or in ntfy, Gotify, Pushover or a signed webhook. Each automation and each theme is a subject of its own, with its unread count, and you
choose per subject: at once, one daily digest, or silent. Set a reminder by asking ("remind me
Thursday at 9 to call the bank") or from the inbox. Phone notifications say only that something
is waiting, never what. What waits for your decision is said again a few times, later each time, until you answer.
([Messages that never mix](inbox-subjects.md), [Notifications](../operations/notifications.md))

## Linked notes and comments

Notes in Files name each other between double brackets, and each one shows which others name it. Beside any file, people write comments, on the whole
or on some words of it, answer them and mark them as settled. In a shared space, several people write in the same file at the same time.
([Notes and comments](notes.md))

## Bank accounts

Let Bragnan read your accounts, and ask what you spent, what arrived or what is left. It only reads: it cannot pay or move money. Connect a bank in
Europe or in the US and Canada, or give a statement file. Experimental, and off until an administrator turns it on.
([Bank accounts](bank.md))

## Health data

Let your phone tell Bragnan how you sleep, walk and train, and ask about it. The phone app sends one line for each day, never each measure. Only models on
your own network read it, unless you allow online ones. Off at first, and experimental. ([Health data](health-data.md))

## The vault

Passwords, API keys, one-time codes and payment cards, encrypted with the instance's master key. The agent uses
a secret through the broker, never sees it in clear text, and asks before each use you have not
allowed. Import from other password managers.
([ADR-0006](../architecture/adr/0006-vault-envelope-encryption.md))

An item can hold more than its kind plans for: **Add a field** gives it a value under the name you choose, such as a client
secret beside a client ID, or the customer number your bank asks for. The value is encrypted like the rest; its name shows without opening the item. The
assistant can use it in a call, in a [header of an API](apis.md#a-second-key-in-a-header) or on a sign-in page, without seeing it. Such fields of Bitwarden,
1Password and Proton Pass are kept by an import. **Duplicate** opens a new item filled in from another: change what differs, then save.
([ADR-0273](../architecture/adr/0273-fields-of-ones-own-in-the-vault.md))

To sign in on a site, the browser fills in a login saved for that site: the username, the
password and the current two-step code, computed on your server. The model never sees them, and
a page on another site cannot get them. To sign up somewhere, Bragnan saves a new login with a
password made on your server, tagged `created-by-bragnan` in the vault, and fills it in the same
way. If the site shows a two-step key, it goes straight to that login without the model seeing
it. A login for a sign-up Bragnan could not confirm is marked "Not confirmed": keep or delete it.
([ADR-0041](../architecture/adr/0041-credentials-in-the-browser.md),
[ADR-0042](../architecture/adr/0042-new-logins-saved-by-the-assistant.md))

Payment cards live in the vault too, encrypted like the rest: only their brand and last four
digits are kept in clear. At a checkout, the browser fills the card in (often in the payment
provider's frame) without the model seeing it, and the assistant pays with a dedicated step that
names the amount, the currency and the product; the page must show that amount. Each payment is
asked first, unless a **purchase rule** you wrote under **Vault → Purchases** allows it: one shop's
site, a largest amount in one currency, optionally a product the page must show, a monthly cap
and an end date. Each card can also have **limits** there: per payment, per day, per week, per
month and in all, in any combination. A payment over one is refused, even if you would approve
it; a card shared with someone binds them too. When your bank asks you to confirm (3-D Secure,
your banking app), the browser is handed to you. Every payment the assistant tried is listed there, with what allowed it. Better
still, connect your **card issuer** (bunq, Privacy.com, Revolut Business, Qonto, Stripe Issuing,
Airwallex or Lithic) and the assistant pays with a [virtual card](virtual-cards.md) made for each
purchase, limited to its amount and closed afterwards. Cards are kept when you import from Bitwarden, 1Password or Proton Pass.
([ADR-0054](../architecture/adr/0054-payment-cards-and-purchase-rules.md))

A 1Password vault can stay where it is: connect it through 1Password Connect and Bragnan lists
its items, then reads a value from 1Password only when it is used. Nothing but names and sites is
kept, and changes are made in 1Password. Give Bragnan a vault of its own with a token that reads
only that vault.
([ADR-0048](../architecture/adr/0048-vault-sources.md))

You can ask Bragnan to delete an item. It shows its name and what uses it, such as a connected API or an automation, and always waits for your
answer: no setting answers for you.

## Ask about something by its address

Paste the address of anything in Bragnan, such as a vault item, a task, a file, a table or an automation, and Bragnan knows what it is: its name, its
state, what uses it. It never reads the password or the key behind it, and it sees only what you can open yourself.

Ask it to delete things, one or several at once: it lists them by name, says what uses each and whether it can come back, and waits for your answer. Files and
folders go to the trash. If one of them cannot be deleted, none is. It never deletes what decides who can sign in, your connected accounts, or what is for
everyone on this Bragnan: you do that on their screens.
([ADR-0277](../architecture/adr/0277-the-assistant-finds-and-deletes-by-address.md))

## Code sandbox and browser

When an administrator runs the sandbox service, the agent can run code in a locked-down container
with no network. It can also read web pages with a browser that only goes out through the egress
proxy. You can watch the browser live and take it over. It can fill in forms for you, and attach
a file from your Files (a CV, a scan) after you approve that file for that site, each time
([ADR-0052](../architecture/adr/0052-browser-file-upload.md)). Activity shows the code of each program
it ran; **Make it an app** turns one you want to keep into an app.
([Code sandbox and browser](../operations/sandbox.md)) All of it can run
[on other machines](../operations/sandbox-machines.md) of yours, to spare the server.

In the **workshop**, the assistant installs software and keeps it for next time: ffmpeg, pandoc, Python and
Node.js packages, whole projects. Each person has their own, apart from the server, from their files and from
their vault. It asks before it installs anything, what runs there has no internet, and the workshop can be put
back as it was or emptied. ([The workshop](workshop.md)) An administrator can also install
**science kits** for everyone, ready-made sets for a field: data and statistics, R, machine
learning, CAD, fluids, chemistry, biology, medicine and studies, maps, finance, astronomy,
writing… ([Science kits](../operations/kits.md))

Internet access for programs, the browser, apps in Rust and the workshop are **off until someone needs
them**. Your assistant then asks: an administrator approves and the request goes on, anyone else sends the
administrators a request and is told of their answer.
([ADR-0091](../architecture/adr/0091-features-on-request.md))

## Apps, skills, APIs and MCP

- **Apps** are WebAssembly modules from registries. Each has only the permissions it declares,
  and you see them before you install it. The agent can also write apps for you in JavaScript,
  tested in seconds with no build. ([Writing apps](../apps/README.md))
- **An app made from an answer can have its page on the web**: on its screen, **Put on the web** gives an address that anyone opens
  without an account, with a password if you want one. Visitors see a copy of the page as it is that day: its
  sliders and tables work, its buttons send nothing. What the page reads from your own services is left out, unless you choose
  to show it; the values are then read again every few minutes at most, however many visitors there are. When you change the app, you
  decide when visitors see it. Take a page off from the same button, or in **My Bragnan → Devices**. An administrator
  turns this on in **Administration → Features**. ([ADR-0202](../architecture/adr/0202-an-app-on-the-web.md))
- **A page of yours can be seen by others**: **Share** invites people, or a shared space, to see it or to change it with you. It can
  also have its own address on the web, with a password and an end if you want them; what it would show to everyone is said before. Your
  email, your bank, your health and the box to ask Bragnan are never on it. An administrator turns the web part on in **Administration →
  Features**. ([Pages](pages.md), [ADR-0270](../architecture/adr/0270-pages-shown-to-others.md))
- **Skills** are reusable procedures. Fifty-nine come with Bragnan, for email, meetings, writing,
  money, travel, home, study and code, kept up to date unless you change them. Others are written by
  you, proposed by Bragnan, imported as a `SKILL.md` or a skill folder with references and scripts, or
  installed from the catalog, where you can share yours. Skills that come from elsewhere wait for your
  review, and a skill's script runs only in the sandbox, after you approve each run.
  ([Skills](../apps/skills.md))
- **Bragnan learns from its requests**: after a hard one, it keeps what worked as a skill and corrects
  a skill that led it wrong. You approve each change, or let it apply them at once; every earlier text
  can be put back. ([What it learns](../apps/skills.md#the-ones-bragnan-learns))
- **Show it once**: share a window, do the work and say what you do. Bragnan writes a skill from the pictures you keep. Experimental, and off at first.
  ([Showing how you do it](demonstrations.md))
- **Packs** put skills, automations, connections and instructions together for one purpose: everyday life, self-employed work, looking for a
  job, studies, content creation, software development. Add one at once in **Skills → Packs**, take only what you want of it, take it away
  again. Make one from what you have and give the file to others. ([Packs](packs.md))
- **Your own checks** are short programs that run before or after an action, and can have your assistant ask, refuse, or hide part of what it
  read. Off by default. ([Your own checks](checks.md))
- **APIs** of the services you use, REST or GraphQL: 52 are ready (Notion, Linear, Jira, Stripe, Home
  Assistant…), any other is connected by its address and its document. The key stays in your vault, the
  assistant never sees it, and it changes nothing there until you allow it. It can also read an API's
  documentation and propose the connection to you. ([Connect an API](apis.md))
- **MCP servers** add tools from outside, over HTTP or as programs run in the sandbox. Ask for one in the
  conversation, then connect it from the card under the answer.
  ([MCP servers](../operations/mcp.md))
- **Agents outside Bragnan**, those of a service or a company that speak A2A: your assistant asks them something or gives them work,
  with your yes. ([Agents outside Bragnan](../operations/mcp.md#agents-outside-bragnan-a2a))

## Voice

Hold to talk, or have a conversation, and hear the answers read aloud. Speech is handled by your
browser, by a voice service on your server that has no route out, or by a provider: each person
chooses. Audio is never stored. ([Voice](../operations/voice.md))

**Talk in real time**, as on the telephone, with a model of OpenAI or Google Gemini that answers at once and stops when you speak. What you ask
for becomes an ordinary request. You can show it your camera or your screen meanwhile. Experimental, and off until an administrator turns it on.
([Talk in real time](talk.md))

**Talk with somebody whose language you do not speak**: each of you speaks on your side of the screen, and hears the other in your own
language. ([Interpreter](interpreter.md))

**Have a number called for you**, to book a table or ask for a price: you approve each call, and read what was said. Experimental, through Twilio, and off
until an administrator turns it on. ([Phone calls](phone-calls.md))

**Have the notes of a video call made for you**: give the link of a Google Meet, Zoom, Microsoft Teams or Jitsi Meet call, and a guest that says it is an AI
comes in, listens and makes the notes. You approve each call, and no sound is kept. Experimental, and off until an administrator turns it on.
([Notes of video calls](calls.md))

## Phone and browser extension

**No app to install?** Open your Bragnan in the browser of your phone and add it to the home screen (on an iPhone: Safari, **Share**, **Add to Home
Screen**). It then opens at once, and without a connection it shows what this device kept: your latest requests and their answers, tasks,
notifications, calendar and the names of your files, never your vault, your bank, your health data or your private requests. You cannot send
anything until the connection is back. **My Bragnan → Profile → Open without a connection** turns it on or off on each device: it is on in the app
added to a home screen, and off in a browser tab. Signing out erases it all. An
administrator can turn it off for everyone in **Administration → Features**.

The phone app has the assistant, inbox, tasks, files, memory and settings. The extension shares
the page you are on, a selection or a screenshot with Bragnan. Both pair directly with your
instance with a one-time code and check its signed key; no third-party account is involved.
Widgets ask it something from the home screen and show what waits; on an iPhone, its Apple Watch app answers too (experimental).
([Phone app](../operations/mobile.md), [Browser extension](../operations/extension.md))

Once an administrator turns it on, the assistant can also read and use pages in **your own browser**, on the sites
you allow one by one in the extension, where you are signed in. Acting always asks you first.
([Your own browser](browser.md))

It can give work on a project to the **coding agent** you installed on your computer, such as Claude Code or Codex, in the folder you allow; and
Bragnan can be one of the agents of your code editor. ([Coding agents](coding-agents.md))

When something is only on your phone, the assistant asks the app for it: where you are, a contact, what your
calendars hold, or an event to add. You see why, and what would be sent, before you send it.
([What your assistant can ask your phone](../operations/mobile.md#what-your-assistant-can-ask-your-phone))

## For administrators

- [Health center](../operations/health.md) and diagnostics
- [Statistics](../operations/statistics.md) and budgets
- [Traces](../operations/traces.md) of what each request did, for Langfuse or an OpenTelemetry tool
- [Updates](../operations/updates.md): notices from a signed release list, never automatic
- People, [roles](roles.md), invitations, [single sign-on](../operations/single-sign-on.md) (OpenID Connect, SAML, LDAP) and API tokens
- A [company directory](../operations/company-directory.md) that gives roles by group, and makes and closes accounts (SCIM)
- [Settings](../operations/settings.md) of the server in the app: connected services, chat apps,
  limits, network, with nothing to restart
- The [command line](../operations/cli.md)
