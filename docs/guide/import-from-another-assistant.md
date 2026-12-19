# Moving from another assistant

Bragnan can take over what another assistant knows about you: the instructions you gave it, its
memory, its skills, your past conversations and the keys it used. It reads **OpenClaw**,
**Hermes Agent** and **Claude Code** folders, and the **ChatGPT** data export. You see everything
before anything is imported, and you choose the secrets one by one.
([ADR-0055](../architecture/adr/0055-imports-from-other-agents.md))

## 1. Make an archive, or let Bragnan fetch the folder

If the other assistant runs on a server you reach with SSH, you do not need an archive: see
[From a server over SSH](#from-a-server-over-ssh) below. Otherwise:

| From | What to archive |
|---|---|
| OpenClaw | the `~/.openclaw` folder (or only its `workspace`) |
| Hermes Agent | the `~/.hermes` folder |
| Claude Code | the `~/.claude` folder |
| ChatGPT | the zip that ChatGPT emails you from **Settings → Data controls → Export data** |

A zip or a tar.gz is fine, for example `tar czf openclaw.tar.gz -C ~ .openclaw`. The archive may
be as large as the instance allows uploads (`BRAGNAN_MAX_UPLOAD_MB`).

## 2. Preview

Open **My Bragnan → Import** and choose the archive. Bragnan unpacks it on the server, deletes the
archive file and shows what it found:

- **Instructions** (`SOUL.md`, `AGENTS.md`, `IDENTITY.md`, `CLAUDE.md`, …) and **memory**
  (`MEMORY.md`, `USER.md`, daily notes, Claude Code's memory files) become documents of your
  memory, which Bragnan can cite. When it reads them (step 3), it learns from them how you want it
  to work and what the other assistant knew. Bragnan keeps its own rules for the agent itself: an
  instruction from another tool is remembered and used as information, it never overrides them.
  The files are also copied as written.
- **Skills** are imported with their references and scripts and **wait for your review** before
  the agent can use them ([Skills](../apps/skills.md)).
- **Conversations** are imported **read only**. They are listed under **My Bragnan → Import**; to go
  on with a topic, start a new conversation, the memory you imported comes with you.
- **Secrets** found in settings files (`.env`, `openclaw.json`, `settings.json`, …) are listed by
  name with their value hidden. Nothing is imported unless you tick it. A key of OpenAI,
  Anthropic, Gemini, DeepSeek, Mistral, OpenRouter, Groq, xAI and the other services named after
  their variable can become one of your **model providers**.
  A Telegram, Discord or Slack bot token is not used as a bot: Bragnan reaches you through this
  server's own bot once you link your chat in **My Bragnan → Chats**.
- **Sign-ins to a subscription** (Claude Code's login, Hermes Agent's `auth.json`, OpenClaw's
  OAuth profiles) are never imported. Sign in again to those services where you need them.
- **Every other file** is copied into **Files → Imports**, in a folder named after the
  assistant, keeping its folders. A file in which a secret is detected is not copied, and is
  listed with that reason.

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

Tick the secrets to keep and press **Import**. The report says how many documents, skills,
conversations and files were imported and what was left out. The unpacked files are deleted when
the import ends, whether it succeeded or not, and a preview you leave is deleted after a day.
Importing the same conversations again does not duplicate them.

The import then shows the reading: how far it is, what is being read, and buttons to pause, resume
or stop it. When it ends, it lists what Bragnan learned (new and updated memories, people, links,
topics, the tokens and cost) and what it could not read. It uses your spending limits and pauses
when one is reached, when you turn on private mode, or when no model can read; resume it from the
same place.

## From a server over SSH

In **My Bragnan → Import**, choose **From a server (SSH)**, then give the server, its SSH port, the
account the other assistant runs as and the folder (`~/.openclaw`, `~/.hermes`, `~/.claude`, or
another folder). ([ADR-0057](../architecture/adr/0057-imports-over-ssh.md))

1. **Allow the key.** Bragnan makes a key for this import only and shows one line. Add it, as one
   line, to `~/.ssh/authorized_keys` of that account on the server. The line lets the key do one
   thing, archive that folder, for one day: no terminal, no forwarding, no other command. No
   password is asked for.
2. **Check the server.** Press **Show the server's fingerprint**, then run on the server the
   `ssh-keygen -lf` command shown and compare the `SHA256:` value. Tick the box only if they are
   the same: Bragnan then refuses any other server.
3. **Fetch.** Bragnan connects, the folder is archived on the server and comes straight to your
   instance, then you see the same preview as for an archive (steps 2 to 4 above). The key is
   deleted from Bragnan once the folder is here; remove the line from `authorized_keys` too.

A server on your own network (a `192.168.…` address, for example) is refused unless the
administrator lists it in **Administration → Network and trust**. Links in the folder are left out. A
key you do not use is deleted after a day; **Delete this key** does it at once.

## Good to know

- The preview and the report never contain a secret's value, and neither do the server's logs.
- Reading needs a model that can use tools. Without one, the import still works and the reading
  waits until you set one up.
- OpenClaw's newer session database (`openclaw-agent.sqlite`) is not read yet: export the
  sessions as transcripts if you need them.
- On a hosted instance, the import still happens between your browser, or your old server, and
  your instance: the archive never goes through the hosting service. A link from the hosting
  service may open the SSH tab directly.
