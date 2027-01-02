# Bragnan in a terminal

`bragnan` on your computer is your assistant without a browser: talk to it, give it the output of a
command, answer what it asks, edit your files with your own editor, and change your settings. It is one
small program that talks to your Bragnan over HTTPS, like the phone app
([ADR-0113](../architecture/adr/0113-bragnan-in-a-terminal.md)).

The `bragnan` command inside the server's container is another program, for whoever runs the instance: see
[Command line of the server](../operations/cli.md).

## Install it

On Linux and macOS:

```sh
mkdir -p ~/.local/bin
curl -fsSL "@REPOSITORY@/releases/latest/download/bragnan-terminal-$(uname -s)-$(uname -m).tar.gz" | tar -xz -C ~/.local/bin
```

`~/.local/bin` must be in your `PATH`; any other folder of it does. To check that a file comes from the
project's releases, download it first, then
`gh attestation verify bragnan-terminal-*.tar.gz --repo OWNER/REPO`. The same command updates it.

There is no file for Windows yet; in WSL, install the one for Linux.

## Pair this computer

1. In the app, open **My Bragnan → Devices → Pair a device** and choose **Terminal**.
2. Copy the command it shows, and run it: `bragnan pair 'bragnan://pair?…'`.

The code in the link works once, for ten minutes. The program checks the key of your server before it sends
it. Without the link, run `bragnan pair`, write the address of your Bragnan, and compare the key it shows with
the one in the app.

The computer then has a session of its own. You see it in **Devices**, where you can end it;
`bragnan logout` ends it from here. Its keys are in `~/.config/bragnan`, in a file only you can read.

## Talk

`bragnan` alone opens a conversation. The actions show as they happen, in grey with what the model thinks and says on the way, and the answer as it is written.

| Write | To |
|---|---|
| `/new` | start a new topic with the next message |
| `/topic The trip` | talk about this topic |
| `/edit A trip to Porto` | ask your last message again in other words; `/back` returns to the version before |
| `/attach report.pdf` | send a file with the next message; several are numbered, for “file 2” in your words |
| `/model <name>` | choose the model of the next messages |
| `/start` | you do not know where to begin: your assistant gets to know you in a few questions |
| `/deep` | make the next message a deep research |
| `/fast`, `/fast off` | [fast mode](fast-mode.md) for the next message, or for the request at work |
| `/goal` | the next message is a [goal](goals.md): Bragnan goes on by itself, turn after turn, until it is reached |
| `/think quick`, `/think deep` | answer the next message at once, or think about it longer |
| `/check` | the answer to the next message is [checked](answers.md#check-before-answering) against what you asked before you get it |
| `/accept`, `/accept off` | in this conversation, your assistant [stops asking before it acts](accept-everything.md), or asks again |
| `/urgent` | the next message goes first; your other requests go on by themselves after it |
| `/plain` | the next message goes without [what your requests usually start with](usual-options.md) |
| `/budget 2 30` | the most the next request may spend and, if you want, how many minutes it may work |
| `/stop` | stop the last request |
| `/sources` | the pages the last answer comes from |
| `/open files` | open a screen of the app |
| a number | choose one of the answers proposed |

Ctrl+C leaves a request to work alone, Ctrl+D leaves the conversation.

`bragnan ask` asks once, and takes what a pipe gives:

```sh
bragnan ask "What is on today?"
journalctl -u nginx -n 100 | bragnan ask "What is wrong here?"
bragnan ask --file contract.pdf --new "What do I sign?"
```

`--private` asks without leaving anything behind, and `--private=blank` without giving the model anything
about you ([private requests](private-requests.md)). In a conversation, `/private` and `/private blank`.

Its answer goes to the standard output, everything else to the error output. It ends with 0 when it is
answered, 1 when it failed, and 3 when it waits for you.

When your assistant needs your approval, it asks where you write, with the same choices as in the app:
similar requests together or one by one, for this time, this request, an hour or always. Press `m` to say something else instead:
what waits is not done, and the request goes on with your words. In a
script nobody can answer: the approval waits, and `bragnan inbox --answer` asks you later.

## This computer

`bragnan computer` lets your assistant work on this computer, in the folders and with the programs you choose here:
see [your computer](computers.md#without-a-window).

## In your code editor

`bragnan acp` is Bragnan in an editor that speaks the Agent Client Protocol, such as Zed or those of JetBrains. The editor starts it by
itself: see [Bragnan in your code editor](coding-agents.md#bragnan-in-your-code-editor).

## The rest

| Command | What it does |
|---|---|
| `bragnan requests` | your requests; `requests follow`, `pause`, `resume`, `retry` (launches one again: where it stopped, or from the beginning with `--anew`), `cancel` |
| `bragnan requests accept <id>` | in its conversation, your assistant [stops asking before it acts](accept-everything.md), and what waits goes on; `--off` takes it back |
| `bragnan requests fast <id>` | it answers now with what it has found, in [fast mode](fast-mode.md); `--off` gives it its time back |
| `bragnan requests urgent <id>` | this one goes first; the others go on by themselves after it, or at once with `--off` |
| `bragnan requests topics` | every topic you asked about; `--sort title`, `requests`…; words to look for |
| `bragnan requests search` | those with all these words; `requests find` lets your assistant look, from what you remember |
| `bragnan requests delete <id>` | deletes one for good, with its answer; asks first, unless `--yes` |
| `bragnan requests helpers` | the helpers of a request and what each does; `--stop 3` stops the third alone |
| `bragnan requests sources` | the pages a request opened, and what else its searches found |
| `bragnan requests compare` | the same message answered by other models: `--model <name>`, up to three times, then `--keep 2` to go on with one |
| `bragnan interpret --to polish` | says in another language what you type, a line at a time, or the words you give it; `--from` when it is not your language |
| `bragnan requests share` | a link that shows a copy of an answer to anyone who has it; `--whole`, `--days 30`; `requests links --stop` ends one |
| `bragnan private` | your private conversations that are still there; `--delete <id>`, `--delete-all` |
| `bragnan brief` | your morning brief; `brief set --time 07:30 --days mo,fr --reads calendar,tasks --words "the weather in Lyon"`, `--gathers two_hours` to [tell your automations of the morning in it](../operations/automations.md#told-in-the-morning-brief), `--spaces all` for those of your shared spaces, `off`, `on`, `now`, `remove` |
| `bragnan inbox` | what waits for your answer, settings people asked for, and what you did not read; `--answer` answers them |
| `bragnan memory` | what is remembered; `memory search`, `add`, `forget` |
| `bragnan memory folders` | folders of your drives kept in the memory; `folders add <drive> <folder>`, `check`, `remove` (`--forget`: its documents too) |
| `bragnan memory tidy` | what it proposes to put together or to forget; `tidy now`, `yes <id>` (`--text`: your own words), `no <id>`, `undo <id>` |
| `bragnan contacts <name>` | somebody's address or number in your [address books](contacts.md); `contacts books`, `import <file.vcf>`, `sync <book>`, `remove <book>` |
| `bragnan bank` | your [bank accounts](bank.md) and their balances; `bank lines <words>` (`--from`, `--to`, `--account`, `--out`, `--in`), `import <file>`, `sync <bank>`, `remove <bank>` |
| `bragnan health-data` | your [health data](health-data.md) of the last 30 days (`--from`, `--to`); `remove` deletes it from Bragnan |
| `bragnan topics` | your topics |
| `bragnan automations` | your [automations](../operations/automations.md); `automations show "Weekly review"`, `pause`, `resume`, `run`; `limits "Weekly review" stop` (or `past`) for what it does at the [limits of one request](../operations/automations.md#past-the-limits-of-one-request); `brief "Weekly review" in` (or `out`, `auto`) for whether the [morning brief](../operations/automations.md#told-in-the-morning-brief) tells it; `approve` shows what waits for you, a change Bragnan proposes or a program, and approves it (`--always` for the next versions too, `automations always "Weekly review" off` to be asked again), `decline`; `automations ask "Weekly review" on Tuesdays rather` asks Bragnan to change it, and without words to repair it |
| `bragnan tables` | your tables; `tables show applications --view "To follow up"`, `tables add applications company=Acme state=Waiting`, `tables set`, `tables import prospects.csv`, `tables export`; `tables copies` says where the copies from connected services are, `--go-on` and `--stop` one |
| `bragnan pages` | your [pages](pages.md); `pages show <page>`, `add "Trip" --start day`, `put <page> weather --with city=Lyon`, `put <page> currencies --with from=EUR --with into=USD,GBP`, `take <page> <widget>`, `tick <page> <checklist> Milk` (`--off`, `--new`, `--remove`), `data`, `set Guests 30`, `set Greenhouse --kind number --api sensors --path /v1/rooms/2 --at /now/temperature`, `read <data>`, `forget <data>`, `first <page>`, `picture <page> <file>` or `--ready sea`, `delete`; `share <page> Nora --change`, `leave <page>`; `web <page> --follow on --until 2027-07-14`, `web <page> --stop` |
| `bragnan chats` | your chat apps, and the groups and topics where your assistant answers; `chats answer <group> all` or `mention`, `chats space <group> <space>`, `chats subject <topic> <subject>`, `chats leave <group>` |
| `bragnan files` | your files; `files get`, `put`, `edit`, `trash`; `files mv notes.md Photos/ --in Work/2027` and `files cp` for several at once, folders with a `/` at their end (`--same-name keep-both`, `replace` or `skip`); `files linked <file>` for the [notes](notes.md) around one, `files comments <file>`, `files comment <file> <words>` (`--about "words of the file"`, `--answers <id>`), `files settle <id>` (`--open`) |
| `bragnan tasks` | your tasks; `tasks add`, `start`, `done`, `reopen`; `tasks leave <task>` leaves one to Bragnan (`--on-its-day`: on the day it is due), `tasks stop <task>` stops it |
| `bragnan apps` | your apps; `apps web` lists those on the web, `apps web <app>` puts one there (`--live on`, `--password`, `--stop`) |
| `bragnan calls` | the [video calls](calls.md) Bragnan joins for you, and where it is; `calls leave` makes it leave the one it is in |
| `bragnan goals` | the [goals](goals.md) Bragnan keeps at; `goals add <goal> --when <how it is known> --turns 8`, `show`, `pause`, `resume`, `turns <goal> <number>`, `stop`, `remove` |
| `bragnan spaces` | the [conversations of your shared spaces](profile-and-spaces.md#conversations-of-a-shared-space); `spaces ask <space> <words>` begins one, which all its members read (`--in <conversation>` goes on with one, `--file` sends a file into the space); `spaces show`, `rename`, `tell` (`--stop`), `delete`; `spaces automations <space>` lists those that answer everybody there (`--stop <automation>` pauses one, `--mute` and `--tell` are for you alone, and so is `--brief <automation> in`, `out` or `auto`, for your morning brief); `spaces members <space>`, `spaces invite <space> <name or email>` (`--as viewer`, `--cancel`), and `spaces invitations` for those you received (`--accept <space>`, `--decline <space>`) |
| `bragnan packs` | the [packs](packs.md) there are; `packs show <pack>`, `add <pack>` (`--only`, `--without`, `--start`), `remove`, and `parts` then `make` for one of yours; a file does as well as a name |
| `bragnan checks` | [your own checks](checks.md); `checks try <file.js> --action <action>`, `add <name> <file.js>`, `show`, `change`, `on`, `off`, `remove` |
| `bragnan settings` | your settings; `settings set language fr`; `settings layouts` draws the arrangements of the home screen, `--phone` those of a phone, `--ask "like a messenger"` lets your assistant say which ones suit you; `settings layouts --keep "Evening" --with list=left --with text=large` keeps one of your own, `--made` lists what it can be made of |
| `bragnan admin settings` | the settings of the instance, for its administrators; `admin set`, `admin reset` |
| `bragnan features` | what the instance can do and whether it is on, for its administrators; `features on browser`, `features off browser` |
| `bragnan versions` | every version of Bragnan and what it changed, for its administrators: `versions 0.13.0` shows its notes, `--summary` and `--translate` ask your assistant |
| `bragnan open` | opens the app, or one of its screens: `bragnan open local models` |
| `bragnan places` | every screen of the app, with what does the same here |

One is named by the end of its id, which the lists show, by its name, or by a part of its name that no
other has. `bragnan files edit notes.md` opens the file in `$EDITOR` and saves a new version. When the file
changed meanwhile, nothing is saved over it, and your text is kept.

A key of the instance never has to be in the history of your shell: `bragnan admin set mail password=?` asks for
it, hidden. A sensitive setting asks for your password when you did not sign in recently.

With `--json`, a command prints what the server answered, for scripts.

## Anything else

Everything the app does goes through its API, and `bragnan api` reaches all of it. Words find an operation; when
only one has them, it says what it takes:

```sh
bragnan api calendar events
bragnan api startRun
bragnan api GET /tasks?limit=5
bragnan api POST /tasks -d '{"title": "Call Sam"}'
```

It does what you can do in the app and nothing more, without asking again: read what an operation does
before you call it.
