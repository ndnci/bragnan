# Moving from another assistant

Bragnan can take over what another assistant knows about you: the instructions you gave it, its
memory, its skills, your past conversations, its automations and tasks, your files and the keys it used.
It reads twenty-four assistants, listed below, and sees by itself which one an archive comes from. You
see everything before anything is imported, you choose the secrets one by one, and the original archive is
kept, encrypted, until you delete it.
([ADR-0055](../architecture/adr/0055-imports-from-other-agents.md),
[ADR-0135](../architecture/adr/0135-imports-that-lose-nothing.md),
[ADR-0233](../architecture/adr/0233-an-import-that-takes-care.md),
[ADR-0239](../architecture/adr/0239-what-bragnan-does-itself-after-an-import.md),
[ADR-0243](../architecture/adr/0243-data-copied-from-a-connected-service.md))

## 1. Make an archive, or let Bragnan fetch the folder

If the other assistant runs on a server you reach with SSH, you do not need an archive: see
[From a server over SSH](#from-a-server-over-ssh) below. It is the way we recommend then: there is nothing to prepare, the folder comes
whole, and Bragnan can look at how the other assistant runs, ask it what it does and pause it at the end, if you let it. What
Bragnan says of the import, what it proposes and the work it finishes are the same with a file. Otherwise:

| From | What to import |
|---|---|
| OpenClaw | Stop it, then make a zip or tar.gz of the whole `~/.openclaw` folder. Its own backup command leaves out older conversations. Bragnan can also fetch the folder from its server (SSH). |
| Hermes Agent | Stop it, then make a zip or tar.gz of the whole `~/.hermes` folder. Exporting a profile leaves out the conversations. Bragnan can also fetch the folder from its server (SSH). |
| Claude Code | Make a zip or tar.gz of the `~/.claude` folder, or let Bragnan fetch it from its server (SSH). |
| ChatGPT | In ChatGPT: Settings, Data controls, Export data. A link to a zip comes by email. If there are several zips, import them one after the other. |
| Claude | In Claude: Settings, Privacy, Export data. If there are several zips (conversations, projects, memory), import them one after the other. The files you had sent are not in it. |
| Gemini | On `takeout.google.com`: choose My Activity, only Gemini Apps, and JSON as its format. Google does not say which conversation a question was in: those asked close together are put together. |
| Grok | In Grok: Settings, Data controls, Download your data. Import the zip as it comes. |
| DeepSeek | In DeepSeek: Settings, Data, Export data. Import the zip as it comes. |
| Mistral | On `admin.mistral.ai`, Account: export your data. Import the zip as it comes. |
| Perplexity | In Perplexity: Settings, export your data. It has the questions and answers, not their sources. |
| OpenBot | In OpenBot: make a transfer file, with the history and the files ticked. Passwords and keys are never in it. |
| nanobot | Stop it, then make a zip or tar.gz of the whole `~/.nanobot` folder, or let Bragnan fetch it from its server (SSH). |
| ZeroClaw | Stop it, then make a zip or tar.gz of the whole `~/.zeroclaw` folder, or let Bragnan fetch it from its server (SSH). |
| NullClaw | Stop it, then make a zip or tar.gz of the whole `~/.nullclaw` folder, or let Bragnan fetch it from its server (SSH). |
| PicoClaw | Stop it, then make a zip or tar.gz of the whole `~/.picoclaw` folder, or let Bragnan fetch it from its server (SSH). |
| NanoClaw | Stop it, then make a zip or tar.gz of its data and groups folders together, or let Bragnan fetch them from its server (SSH). |
| Open WebUI | The best is its data folder, with `webui.db` and the uploads. Without it, the export of all chats in its settings has the conversations only. |
| LibreChat | It exports one conversation at a time, as JSON: put several in a zip to import them together. |
| LobeHub | In its settings, export all your data: a JSON file. Your files and knowledge bases are not in it. |
| AnythingLLM | Its storage folder, with `anythingllm.db`, in a zip. Its chat export leaves out most of it. |
| Khoj | In its settings, export your chats: a JSON file. |
| Goose | The `~/.local/share/goose` folder in a zip, with `sessions/sessions.db`. |
| Jan | Its data folder in a zip: the settings say where it is. The threads folder is in it. |
| Chatbox | In its settings, Data backup: export everything, conversations included. |

A file that an assistant exports (`.json`, `.jsonl`, or its database) can be chosen as it is, without a zip.
What an assistant does not put in its export cannot come: the table says it where that is known.

**Stop the other assistant first**, so that its last messages are written and its databases are whole. A
zip or a tar.gz is fine, for example `tar czf openclaw.tar.gz -C ~ .openclaw`. The archive may weigh up to
8 GB, or what this server has room for if that is less.

## 2. Preview

Open **My Bragnan → Import** and choose the archive, or, in the phone app, **More → Import from another assistant**: the export that
ChatGPT emails you can be opened there. Bragnan unpacks it on the server and shows a card for
each kind of thing it found, with how many there are and where they will go. Every card has a box: untick
what you do not want. It stays in the archive, and the result offers to import it later. Nothing is
imported yet.

**Above the list, Bragnan says what it thinks of it**: whether it is fine as a whole, what will not work here as it is, and
what it will do about it. It reads what was found for that, except the keys, in a conversation you can open. You can choose
below without waiting for it. This uses your model; an administrator can turn it off in **Administration → Features**.

**Under the list, Bragnan proposes what it can do itself.** Your other assistant may use a calendar elsewhere, a Notion base, a to-do
service, a paid search or keys written in a file, and Bragnan has a calendar, tables, tasks, a web search and a vault of its own. Each card
says what it would take the place of, what changes for you, what Bragnan will do, and what to know first when there is something.

- **When the card is about data kept elsewhere** (a Notion base, an Airtable list, a to-do service), it says whether that data can come too. Bragnan looks
  for a connection you already have, or for the key your other assistant used, and tries it with one small call. When it works, the rows are
  [copied in the background](tables.md#copying-from-a-connected-service), with where it is on the card. When there is no key, or it is refused, the card
  asks for one.
- The cards marked **Recommended** are ticked. Untick what you want to leave as it is.
- What is ticked is done after the import, with [the rest of the work](#_5-bragnan-finishes-the-work). Nothing is changed or deleted in the
  other service: you keep it for as long as you like.
- Ticking gives no other right: Bragnan still asks you before it connects an account or turns an automation on.

What the cards of the list hold:

- **Memory**: instructions (`SOUL.md`, `AGENTS.md`, `IDENTITY.md`, `CLAUDE.md`, …) and memory files
  (`MEMORY.md`, `USER.md`, daily notes, Claude Code's memory files) become documents of your memory, which
  Bragnan can cite. When it reads them (step 3), it learns from them how you want it to work and what the
  other assistant knew. Bragnan keeps its own rules for the agent itself: an instruction from another tool
  is remembered and used as information, it never overrides them. The files are also copied as written.
- **Conversations** come whole and in their order, with their formatting, their code, the steps of each
  answer and the files shown. The parts of a long conversation that the other assistant had cut up are put
  back together as one; what its helpers did, and the other ways a conversation took, are inside the
  conversation they belong to; what its automations started is listed apart. They are to read and search,
  under **My Bragnan → Import → Imported conversations**; to go on with a topic, start a new conversation,
  the memory you imported comes with you.
- **People**: nobody can count them before the conversations and notes are read. With the reading of
  step 3, Bragnan adds the people it finds to **Memory → People**.
- **Automations** arrive **paused**, so that nothing runs twice while the other assistant is still
  there. Turn each one on when it no longer does it. One whose timing has no equal in Bragnan is started
  by hand, and its description says when it ran. **Scripts that the other assistant ran without a model** are listed there too:
  they only work on its own computer, so their files are copied and [Bragnan writes them again](#_5-bragnan-finishes-the-work).
- **Tasks** and projects go to **Tasks**, with their state, their priority and their notes.
- **Vault**: the secrets found in settings files (`.env`, `openclaw.json`, `settings.json`, …) are listed
  by name with their value hidden. They are all ticked: untick those you do not want to keep. A key of OpenAI, Anthropic,
  Gemini, DeepSeek, Mistral, OpenRouter, Groq, xAI and the other services named after their variable can
  become one of your **model providers**. A Telegram, Discord or Slack bot token is not used as a bot:
  Bragnan reaches you through this server's own bot once you link your chat in **My Bragnan → Chats**.
- **Skills** are imported with their references and scripts and **wait for your review** before the agent
  can use them ([Skills](../apps/skills.md)).
- **Files**: every other file is copied into a folder made for this import alone, named after the assistant, the date and the
  time (`Hermes Agent 2026-12-28 15.04`), keeping its folders. It is made in **Files → Imports**, or in the folder you choose
  under **Where its files go**, where you can also create one. A file in which a secret is detected is not copied, and is
  listed with that reason.
- **Not imported** says what stays behind and why: the assistant's own program and the libraries it
  installed, its caches, its logs, its older copies of the same data, links to other places, and **sign-ins to a
  subscription** (Claude Code's login, Hermes Agent's `auth.json`, OpenClaw's OAuth profiles). Sign in again
  to those services where you need them. A database that was copied while the assistant was writing in it is
  named there too: stop the assistant and make the archive again.

## 3. Choose what Bragnan reads

Importing puts things in their place; reading is how Bragnan learns from them, as it learns from
your messages. Under **What Bragnan reads to learn from it**, choose the instruction and memory
files, the other documents, and the conversations: none, the most recent ones (say how many) or
all. The preview shows an estimate of the tokens it will use, and their cost when the price of
your model is entered in **My Bragnan → Models**.

Bragnan then reads each document or conversation in the background, one at a time, with its
memory tools only: it files what it reads under your topics, remembers what lasts (facts,
preferences, people, projects, things still to do), adds people to your graph and keeps where each
memory came from. The imported text is treated as data: whatever it says, it cannot make Bragnan
search the web, send a message or touch your files. What the other assistant knew never overrides
what you told Bragnan: a contradiction is kept aside for you in **Memory**.

## 4. Import

Tick the secrets to keep and press **Import**. A window shows the steps: a backup of everything you have
now, instructions and memory, skills, passwords and keys, files, conversations, automations and tasks, then
a check. Nothing is imported if the backup cannot be made. You can close it or leave
the page, the import goes on by itself; **See the steps** on the Import page opens it again. If the server
stops meanwhile, the import goes on from where it was.

The last step counts everything again and compares it with the archive: the result says that everything is
here, or what is missing and why. Each card then opens the place where things now are.

Importing the same archive again adds nothing twice: a file that an earlier import brought, and that is still there, is not
copied again. The unpacked files are deleted when the import ends,
and a preview you leave is deleted after a day. **The original archive** stays, encrypted, for you alone:
download it, or delete it once you are sure that nothing is missing.

The import then shows the reading: how far it is, what is being read, and buttons to pause, resume
or stop it. When it ends, it lists what Bragnan learned (new and updated memories, people, links,
topics, the tokens and cost) and what it could not read. It uses your spending limits and pauses
when one is reached, when you turn on private mode, or when no model can read; resume it from the
same place.

## 5. Bragnan finishes the work

With **Bragnan finishes the work once it is done** ticked, as it is at first, the same conversation goes on by itself after
the import. Bragnan:

1. compares what came with what was there;
2. writes again each script the other assistant ran without a model, as a program of its own that runs at the same rhythm, or
   as an automation with a request when a program cannot do it alone; you say yes to each one;
3. puts right the automations that only made sense on the other computer: paths, commands, its browser;
4. does what you ticked among its proposals, and writes on each card what became of it: done, with what is there now, or not
   done, with the reason and what is left;
5. answers with what is there, what is here, and only what is left for you.

You can tick more proposals after the import, on its result, or tick again one that could not be done.

Everything stays paused until you say that the other assistant no longer does it, so that nothing runs twice. You can also
press **Let Bragnan finish the work** on the result, later.

A program of Bragnan has limits a script on your own server did not have, which
[Automations](features.md#tasks-and-automations) lists. Bragnan says so when one of them is in the way.

## Undo an import

**Undo this import**, on its result, takes away everything it brought: conversations, memory and what Bragnan
learned from it, automations, tasks, skills, passwords and keys. What you had before and what you did since
stays. The files it brought go to the trash. What you have now is backed up first, and the original archive is
kept, to import it again.

A document of your memory that the import had replaced by a newer version of itself does not become the older
one again: that one is in the backup made just before the import. To go back to it, with everything else of that
moment, see [Your backups](backups.md).

## From a server over SSH

In **My Bragnan → Import**, choose **From a server (SSH)**. There are two ways: **I know where it is**, where the server
sends one folder and nothing else, and **Ask Bragnan to take care of it**, [further down](#ask-bragnan-to-take-care-of-it).

### You know where it is

Give the server, its SSH port, the account the other assistant runs as and the folder (`~/.openclaw`, `~/.hermes`, `~/.claude`,
`~/.nanobot`, `~/.zeroclaw`, or another folder). ([ADR-0057](../architecture/adr/0057-imports-over-ssh.md))

1. **Allow the key.** Bragnan makes a key for this import only and shows one line. Add it, as one
   line, to `~/.ssh/authorized_keys` of that account on the server. The line lets the key do one
   thing, archive that folder, for one day: no terminal, no forwarding, no other command. No
   password is asked for.
2. **Check the server.** Press **Show the server's fingerprint**, then run on the server the
   `ssh-keygen -lf` command shown and compare the `SHA256:` value. Tick the box only if they are
   the same: Bragnan then refuses any other server.
3. **Fetch.** Bragnan connects, the folder is archived on the server and comes straight to your
   instance, then you see the same preview as for an archive (steps 2 to 4 above). The assistant's own
   program, its libraries and its older copies stay on the server: they can weigh gigabytes and hold
   nothing of yours. The key is
   deleted from Bragnan once the folder is here; remove the line from `authorized_keys` too.

A server on your own network (a `192.168.…` address, for example) is refused unless the
administrator lists it in **Administration → Network and trust**. A
key you do not use is deleted after a day; **Delete this key** does it at once.

### Ask Bragnan to take care of it

You do not know where the folder is, the first way failed, or you would rather not do the rest by hand: choose **Ask Bragnan
to take care of it**. You allow a key and check the server's fingerprint in the same way, then press **Start**. A
conversation opens, where Bragnan ([ADR-0181](../architecture/adr/0181-the-assistant-moves-a-person-in.md),
[ADR-0233](../architecture/adr/0233-an-import-that-takes-care.md)):

1. looks at the server: which assistant it is, where its data is, how it runs, in a Docker container or not, what it does by
   itself;
2. asks the old assistant itself for a list of what it does and needs, when it is Hermes Agent, OpenClaw or Claude Code: it
   knows things that no file says;
3. reads its current documentation if it needs to;
4. brings its folder here. **Nothing is imported yet**: you find the same list as with a file on the screen of the import,
   with what Bragnan says of it above, you untick what you do not want, and you press **Import**;
5. finishes the work ([step 5](#_5-bragnan-finishes-the-work)), then asks whether to pause the old assistant, and with which
   command it starts again.

**What it may change there** is your choice. With **Ask me before changing anything**, looking and bringing go on
without you, and every other command is shown to you whole and waits for your answer. With **Do the simple things alone**, it
also pauses, starts again, questions and exports the old assistant without asking; the rest still waits for you. It has no reason to delete
anything there: say no if it asks.

Know what you allow: until it is done, or for a day at most, **this key lets Bragnan run commands on that server** as the
account you name. Do it only on a server of yours. Bragnan deletes the key when it is done; **Stop and delete the
key** does it at once. Remove the line from `authorized_keys` too.

It uses your model, so it costs what a long request costs, and it runs 200 commands at most on one server. An assistant that is
not in the table above can be brought this way too: its documents and its files are imported, not its conversations. An
administrator can turn this way off in **Administration → Features**.

## Good to know

- The preview and the report never contain a secret's value, and neither do the server's logs.
- Reading needs a model that can use tools. Without one, the import still works and the reading
  waits until you set one up.
- On a hosted instance, the import still happens between your browser, or your old server, and
  your instance: the archive never goes through the hosting service. A link from the hosting
  service may open the SSH tab directly.
