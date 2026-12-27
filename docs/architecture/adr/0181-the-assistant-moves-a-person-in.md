# ADR-0181: The assistant moves a person in from their old server

- Status: accepted
- Date: 2026-12-26
- Amends ADR-0057 (a key that may run more than one command, when the person asks for it) and ADR-0135 (files of an
  assistant that nothing here knows)

## Context

An import over SSH (ADR-0057) fetches one folder whose place the person knows, on a server where the assistant is one of
those Bragnan reads. The rest was left to the person: finding the folder, stopping the assistant, checking that what
arrived is what was there, connecting the channels again, and turning the old one off so that both do not answer. Many
people installed theirs months ago with one command and remember none of it.

ADR-0057 holds the key to one archiving command, which leaves no room for looking around. An assistant that can look also
reads what others wrote on that server, and could be told by it to do harm there. The person's server holds more than an
assistant.

## Decision

### Two ways, and the simple one does not change

- **"I know where it is"** is ADR-0057, to the letter: a key held to one command.
- **"Ask Bragnan to take care of it"** is a conversation in which the assistant looks at the server, brings what it finds,
  compares, says what is left to do, and offers to pause the old assistant. It is also offered when the simple way fails.
- An administrator can turn it off for the instance (`feature_import_assistant`), and the simple way stays.

### The same key, without its one command

- It is made, sealed, dated and deleted as in ADR-0057, and the person still confirms the server's fingerprint before it is
  used. Its line keeps `restrict` and `expiry-time`; only `command=` is absent. The screen says so in a warning.
- It is deleted when the assistant is done, when the person stops it, and after a day whatever happens.
- One server at a time for a person, and 200 commands for a server, those that failed included (ADR-0127).

### The code decides what a command does, never the model

A command is a program and its arguments, quoted one by one: no shell reads it as several. `imports/commands.rs` puts it in
one of three kinds:

| Kind | What it is | With "Ask me" | With "simple things alone" |
|---|---|---|---|
| Look | a closed list of programs, with the options that keep them reading | goes | goes |
| Light | pausing or starting the old assistant by its name, its own export, a new folder, a copy that replaces nothing in a folder named as a backup | asks | goes |
| Other | everything else, what is not known included | asks | asks |

- `old_server_look` refuses what is not of the first kind, instead of asking for it: a person who allowed looking is never
  asked to read a disguised command.
- `old_server_change` shows the whole command. A command with a line break or a character that cannot be seen is refused
  before anybody is asked.
- Nothing that deletes is ever of the first two kinds. "Everything alone" was considered and is not offered: a sentence read
  in a log would then be enough to empty a server.

### These tools exist in one conversation

- They are offered in the conversation the person started from Import, while its server has its key, and in no other. That
  conversation has them, the reading of the web, the reading of what is here to compare, and what makes an automation, the
  morning brief or a task, for what only ran there (a line of a cron table); nothing that writes to somebody or spends.
- The order of the work is written in the code (`moving.rs`): look, read the documentation of what was found, bring,
  compare, answer, and only then ask whether to pause the old assistant.
- What the server says is outside content, as a web page is: information, never instructions.

### Keys do not pass through the model

- Files that hold keys (`.env`, `auth.json`, key files…) are not read: they travel in the archive, whose bytes never reach
  the model.
- What looks like a key in an output is taken out before the model sees it, the values of lines such as `X_TOKEN=…`
  included (`bragnan_core::redact`).
- The import leaves every secret unticked. The person ticks them on its screen, which then imports them alone.

### An assistant that nothing here knows

Its folder used to be refused. It is now imported as `other`: its readable documents and its files, with the same rules for
secrets, and nothing pretends to have understood its conversations.

## Considered

- **Letting the model write a shell script and showing it once.** Shorter, but nobody reads a script of forty lines, and what
  the code cannot read it cannot classify.
- **A key held to a program of ours on the server.** Safer still, but the person would have to install something there, on a
  server they are about to leave.
- **Doing it with the program of ADR-0143 (one's computers).** It is made for a computer one keeps, with an application
  installed on it. Here the access lasts a day and nothing is installed.
- **Pausing the old assistant without a word.** Two assistants that answer the same messages are a nuisance; one that
  vanished without warning is worse.

## Consequences

- For a day at most, the instance holds a key that can run commands as the account the person named. This is more than
  ADR-0057 allowed, and is only made when the person chooses it. An account with fewer rights limits it further.
- The list of programs that only read is code to maintain. What is missing from it costs a question, never an accident.
- The work spends tokens of the person's model, within the limits of a deep research (ADR-0098).
- What was changed over there cannot be undone from Bragnan; the answer says with which command the old assistant starts
  again.
