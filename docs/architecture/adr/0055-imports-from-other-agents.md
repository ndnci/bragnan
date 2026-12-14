# ADR-0055: Imports from other agents

Status: Accepted, amended by [ADR-0056](0056-reading-what-was-imported.md) (instructions and memory become documents read by a digest) and [ADR-0057](0057-imports-over-ssh.md) (the instance can fetch the folder over SSH) · Date: 2026-12-14

## Context
People arrive with years of context in another assistant: instructions they wrote, memory the
assistant kept, skills, past conversations and the keys that made it work. Moving that by hand is
slow and error prone, and a careless move copies secrets into places they do not belong (memory,
files, logs). The four sources people ask about keep their data on disk or in an export:

| Source | What a person can archive | Where things are |
|---|---|---|
| OpenClaw | `~/.openclaw` | `openclaw.json` (JSON5 settings: model provider keys, channel bot tokens, `env`), `workspace/` (`AGENTS.md`, `SOUL.md`, `USER.md`, `IDENTITY.md`, `TOOLS.md`, `HEARTBEAT.md`, `BOOT.md`, `MEMORY.md`, `memory/YYYY-MM-DD.md`, `skills/<name>/SKILL.md`), `agents/<id>/sessions/*.jsonl` (transcripts), `agents/<id>/agent/auth-profiles.json` (API keys and subscription logins), `credentials/` (channel and login state) |
| Hermes Agent | `~/.hermes` | `SOUL.md`, `memories/MEMORY.md`, `memories/USER.md`, `skills/<category>/<name>/SKILL.md`, `state.db` (SQLite: `sessions`, `messages`), `.env` (API keys, bot tokens), `auth.json` (subscription logins), `config.yaml` |
| Claude Code | `~/.claude` | `CLAUDE.md`, `projects/<project>/<session>.jsonl` (transcripts), `projects/<project>/memory/*.md` (automatic memory, one fact per file with a `type`), `skills/<name>/SKILL.md`, `agents/`, `commands/`, `settings.json` (`env`), `.credentials.json` (subscription login) |
| ChatGPT | the data export (Settings, Data controls) | `conversations.json` (each conversation a tree of messages), `user.json`, `chat.html`, uploaded and generated files |

The cloud contract (ADR-0035) says no data plane call carries content, secret values or instance
keys, and that the control plane cannot read content. Memory is data, never instructions
(ADR-0011, ADR-0039); secrets live only in the vault (ADR-0006); skills from elsewhere start in
review (ADR-0019, ADR-0053).

## Decision

### One archive, a preview, then one click
- **Upload.** `POST /api/v1/imports?name=…` takes a zip or tar.gz archive as the raw body (at most
  `BRAGNAN_MAX_UPLOAD_MB`), streamed to the staging directory. It is unpacked at once into a
  private directory (`<staging>/imports/<id>/`) and the archive file is deleted. Unpacking refuses
  links, absolute paths and `..`, and stops at 50,000 entries, 2 GB unpacked, 200 MB per file and
  a hundredfold expansion of the archive.
- **Detection.** The platform is recognised from marker files, whether the archive holds the
  folder itself or its contents (`openclaw.json` or an OpenClaw workspace; `state.db`,
  `memories/` or `SOUL.md` with `.env` for Hermes; `projects/*/*.jsonl`, `.credentials.json` or
  `CLAUDE.md` with `settings.json` for Claude Code; `conversations.json` for ChatGPT). An archive
  that matches none is refused and removed.
- **Preview (dry run).** Nothing is written but the import's row: the response lists, file by
  file, what will be imported and where (memory, skills, conversations, Files), what will not and
  why, and the secrets found. Secrets are shown by name, kind and source with the value masked
  (`••••` and the last four characters when the value is long enough); the value never leaves
  the unpacked directory before the run.
- **Run.** `POST /api/v1/imports/{id}/run` with the secrets the person ticked. It imports, writes
  the report and deletes the unpacked directory, whatever the outcome. `DELETE /api/v1/imports/{id}`
  cancels a preview and deletes it too; a preview left more than 24 hours is cancelled and
  deleted. Imports are private to their person (row-level security) and listed by
  `GET /api/v1/imports`.

### Where each thing goes
Amended by ADR-0056: instruction and memory files are now kept as memory documents and learned
from by reading them in runs with the memory tools only, not cut into memory items here.

- **Instructions** (`SOUL.md`, `AGENTS.md`, `IDENTITY.md`, `TOOLS.md`, `HEARTBEAT.md`, `BOOT.md`,
  `CLAUDE.md`). Bragnan has no free-form instruction setting: the system prompt is Bragnan's
  own, and what a person wants remembered about how to work for them is **procedural memory**,
  recalled as data. Each instruction (a list item or paragraph) becomes a procedural memory item,
  `confirmed` (the person wrote it), and the file itself is kept in Files as written. Lines that
  look like a secret are left out and counted.
- **Memory** (`MEMORY.md`, `USER.md`, daily notes, Claude Code's memory files). Each document
  becomes a memory source of kind `import` with the origin `import:<platform>/<path>`, and each
  item of it a memory item (author `import`): `USER.md` and Claude Code's `user` memories go to
  the `profile` layer, daily notes to `episodic` (dated), Claude Code's `feedback` memories to
  `procedural`, the rest to `semantic`. Items written by the other assistant are `inferred`, the
  person's own `confirmed`. Duplicates are recognised by the memory store as for any import.
- **Skills** go through the skill folder import (ADR-0053): each `SKILL.md` with its
  `references/` and `scripts/`, **in review**, with its source in the provenance. A skill that
  cannot be read is listed with the reason.
- **Conversations** (OpenClaw and Claude Code transcripts, Hermes `state.db`, ChatGPT's
  `conversations.json`) become conversations marked `imported_from` with their dates; only what
  the person and the assistant said is kept (tool calls, tool results and hidden system messages
  are not), lines that look like a secret are masked, and a conversation already imported is not
  imported again. An imported conversation is **read only**: a new request never continues it
  (neither by default nor by its id), so text written by another assistant is never replayed to
  the model as the person's own words. They are listed with their source in the import screen.
- **Secrets** (`.env`, `openclaw.json`, `auth-profiles.json`, `settings.json` `env`) are offered
  one by one and imported **only when ticked**: an API key or token as an `api_key` item, a
  user name and password as a `login`, anything else as a `note`, tagged `imported`. A key of a
  model provider Bragnan supports (OpenAI, Anthropic, Gemini, DeepSeek, Mistral, OpenRouter) may
  instead become a model provider of the person. A chat bot token (Telegram, Discord, Slack) is
  never wired as a bot: Bragnan reaches people through the instance's own bot and a linked chat,
  so the report points to **Chats** to link one; the token may be kept in the vault if ticked.
- **Subscription logins** (Claude Code's `.credentials.json`, Hermes `auth.json`, OAuth profiles
  of OpenClaw) are **never imported**: they belong to another product's client. They are reported
  so the person knows to sign in to that service again where needed.
- **Nothing lost.** Every other file is copied into Files under `Imports/<platform>/` with its
  path, and listed. Files that hold secrets are not copied: the known settings and credential
  files above, and any text file in which a secret is detected. They are listed with that reason.
  OpenClaw's `openclaw-agent.sqlite` (newer session store with login profiles) is not read and not
  copied; its search index (`memory/*.sqlite`) is derived data and skipped.

### No secret in logs, events or the report
The report and the preview carry names, paths, counts and masked values only. Tracing records the
import's id, platform and counts. Values are read from the unpacked directory at the moment they
are written to the vault or to a provider (encrypted with the person's envelope, ADR-0006), held
in zeroizing memory, and the directory is deleted at the end.

### The cloud contract: a link, not an archive
The data plane contract gains an additive v1 operation, `POST /instances/{instance_id}/imports`
(`createImportLink`), which returns an `ImportLink`: the instance's import page
(`<public URL>/import`) and the platform it was asked for. The archive goes from the person's
browser straight to their instance, over the instance's own TLS, after they sign in there. It
never passes through the control plane or the data plane agent: an operation "taking an archive"
would make the control plane carry content, which v1 forbids and which would let it read the
person's memory and keys.

## Consequences
- A person brings memory, skills, conversations and keys in one step, sees everything before it
  happens, and decides secret by secret.
- Instructions become recalled memory, not part of Bragnan's system prompt. A rule that
  only made sense inside another product (its tools, its files) is imported as a memory the
  person can edit or delete.
- Imported conversations cannot be continued; a person starts a new one (the agent recalls the
  memory imported with them).
- Formats change upstream. Unknown files are never lost (they land in Files), but a new place
  where memory or secrets are kept needs a change here. OpenClaw's SQLite session store is not
  read yet.
- Archives can be large: the unpacked copy uses staging space until the run or 24 hours.

## Alternatives considered
- **Import instructions into the system prompt.** Rejected: text from another tool would get
  instruction authority over the agent (ADR-0039).
- **Import every secret found.** Rejected: secrets are opted in one by one.
- **Continue imported conversations.** Rejected for now: the other assistant's words would be
  replayed as context with the person's authority.
- **Upload through the control plane.** Rejected: see the cloud contract above.
