# Moving from another assistant

Bragnan can take over what another assistant knows about you: the instructions you gave it, its
memory, its skills, your past conversations and the keys it used. It reads **OpenClaw**,
**Hermes Agent** and **Claude Code** folders, and the **ChatGPT** data export. You see everything
before anything is imported, and you choose the secrets one by one.
([ADR-0055](../architecture/adr/0055-imports-from-other-agents.md))

## 1. Make an archive

| From | What to archive |
|---|---|
| OpenClaw | the `~/.openclaw` folder (or only its `workspace`) |
| Hermes Agent | the `~/.hermes` folder |
| Claude Code | the `~/.claude` folder |
| ChatGPT | the zip that ChatGPT emails you from **Settings → Data controls → Export data** |

A zip or a tar.gz is fine, for example `tar czf openclaw.tar.gz -C ~ .openclaw`. The archive may
be as large as the instance allows uploads (`BRAGNAN_MAX_UPLOAD_MB`).

## 2. Preview

Open **Settings → Import** and choose the archive. Bragnan unpacks it on the server, deletes the
archive file and shows what it found:

- **Instructions** (`SOUL.md`, `AGENTS.md`, `IDENTITY.md`, `CLAUDE.md`, …) become memories of how
  to work for you. Bragnan keeps its own rules for the agent itself: an instruction from another
  tool is remembered and used as information, it never overrides them. The files are also copied
  as written.
- **Memory** (`MEMORY.md`, `USER.md`, daily notes, Claude Code's memory files) becomes memories,
  each with the file it came from. Facts about you go to your profile, daily notes keep their
  date.
- **Skills** are imported with their references and scripts and **wait for your review** before
  the agent can use them ([Skills](../apps/skills.md)).
- **Conversations** are imported **read only**. They are listed under **Settings → Import**; to go
  on with a topic, start a new conversation, the memory you imported comes with you.
- **Secrets** found in settings files (`.env`, `openclaw.json`, `settings.json`, …) are listed by
  name with their value hidden. Nothing is imported unless you tick it. A key of OpenAI,
  Anthropic, Gemini, DeepSeek, Mistral or OpenRouter can become one of your **model providers**.
  A Telegram, Discord or Slack bot token is not used as a bot: Bragnan reaches you through this
  server's own bot once you link your chat in **Your account → Chats**.
- **Sign-ins to a subscription** (Claude Code's login, Hermes Agent's `auth.json`, OpenClaw's
  OAuth profiles) are never imported. Sign in again to those services where you need them.
- **Every other file** is copied into **Files → Imports**, in a folder named after the
  assistant, keeping its folders. A file in which a secret is detected is not copied, and is
  listed with that reason.

## 3. Import

Tick the secrets to keep and press **Import**. The report says how many memories, skills,
conversations and files were imported and what was left out. The unpacked files are deleted when
the import ends, whether it succeeded or not, and a preview you leave is deleted after a day.
Importing the same conversations again does not duplicate them.

## Good to know

- The preview and the report never contain a secret's value, and neither do the server's logs.
- OpenClaw's newer session database (`openclaw-agent.sqlite`) is not read yet: export the
  sessions as transcripts if you need them.
- On a hosted instance, the import still happens between your browser and your instance: the
  archive never goes through the hosting service.
