# ADR-0135: An import from another assistant loses nothing, and proves it

- Status: accepted
- Date: 2026-12-23
- Completes ADR-0055, ADR-0056 and ADR-0057

## Context

The first import (ADR-0055) copied what it understood and deleted the archive. Read against the real code of Hermes
Agent and OpenClaw, it lost or spoiled a good part of what they keep:

- **Conversations.** Hermes cuts a long conversation in several sessions when its model's memory is full, and OpenClaw
  starts a new one at each reset: one conversation arrived as dozens. The newer database of OpenClaw was not read. The
  tools used, the reasoning, the files shown and the answers that were asked again were dropped or mixed in.
- **What ran by itself, the tasks and the projects** went to Files as databases that nobody can open.
- **Size.** A server that has been used for a year holds more than the limits allowed: 512 MB an archive, 50,000
  entries, 200 MB a file. Over SSH the program itself, its libraries and its browser came along. A single link in the
  folder refused the whole archive.
- **No proof.** The report gave what had been imported, never what should have been.

People move to Bragnan once. What is lost on that day is lost for good, often without anybody noticing.

## Decision

- **The archive is kept as it came**, encrypted under a key of its own (`bragnan_vault::files`: parts of 1 MB, each bound
  to its place and to the end of the file), in the instance's file storage, until its owner deletes it. Whatever an
  import does not understand can still be taken later.
- **Code copies, never a model.** Each format is read by a program, from what the other program's own source writes. A
  model only reads afterwards, to learn (ADR-0056): it can add to the memory, not change or lose what was copied.
- **A conversation is what the person lived**, not what the other program stored. Sessions that continue one another
  become one; repeated messages are kept once; helpers and other ways taken go under the conversation they belong to;
  what automations started is apart. What is left out of the messages (undone, repeated, internal) is counted and said.
- **Formatting, code, steps, reasoning and files stay**: text is kept as the Markdown it was, tools and reasoning in the
  message's own steps, and a file shown points to its copy in Files.
- **What ran by itself arrives paused**, because the other assistant may still be running it. A rhythm that has no exact
  equal here is not approached: the automation is started by hand and its description says when it ran.
- **The person chooses the kinds of things that come.** What they leave aside is counted in the report and comes later
  from the same archive with one button; the messages imported before their files then find them.
- **What stays behind is named with its reason**: the program and its libraries, logs, older copies, links, sign-ins, a
  database copied while it was being written.
- **The worker does the import, step by step**, each step written down as it goes. The window can be closed and opened
  again. A job cut short is taken again three times, from the archive; what each import made is written in
  `agent_import_items`, so that nothing is made twice and an import can be undone.
- **The last step counts.** Conversations, messages, files, tasks and automations found in Bragnan are compared with what
  the archive holds, and the result says so in one line, or says what is missing.
- **The limits are the server's room**: 8 GB an archive, 500,000 entries, 50 GB unpacked, never more than what leaves 3 GB
  free on the disk, and still at most a hundred times what the archive weighs.
- **An assistant is told by what its files hold**, never by the name of the archive (`imports/others.rs`): twenty-four
  of them, self-hosted or not. Few document their export; each reader is written from the assistant's own code when it
  is public, and otherwise from the notes of those who read many exports. A field that is not there never stops a
  reader, and a file that nothing reads is copied and named.
- **What an export does not say is not invented.** Google does not say which conversation a question to Gemini was in:
  questions asked within thirty minutes of each other are put together, and the page says so.

## Considered

- **Asking the other assistant for its own data over SSH.** It would describe what it remembers instead of giving what it
  holds, would spend tokens and could leave things out without knowing. Everything it has is in its folder.
- **Following links.** One could point anywhere on this server. They are named instead.
- **Refusing a database that is not whole.** What can be read is imported, and the preview says that the end may be
  missing.
- **Importing conversations as conversations that go on.** The answers would be Bragnan's in appearance and the context
  the other assistant had is not there. They are to read and search.

## Consequences

- `kept_files` holds files that no folder shows. Moving the storage of the instance moves them too, and rotating the
  master key rewraps their keys.
- An archive takes room on the server until it is deleted, and the Import page says how much.
- A new version of another assistant can change its format. An unknown shape is named in the preview, its files are
  copied, and the archive waits for a reader.
