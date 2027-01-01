# ADR-0290: The program of an automation uses Bragnan by itself

Status: Accepted · Date: 2026-12-31 · Amends [ADR-0066](0066-automation-programs.md), [ADR-0234](0234-programs-beside-the-workshop.md)

## Context
The program of an automation reached the sites it listed, kept a few notes of its own, and could do nothing in Bragnan: neither read a table of the person, nor add a row to
it, nor create a task, nor call a service that they had connected. For any of these it had to wake the assistant, which starts a request with a model. An automation that publishes once an hour the
next line of a table therefore paid a model twenty-four times a day to copy a text that was already written, slower and less surely than ten lines of code would have.

What makes it delicate is what ADR-0066 promises: what the model writes never widens what it may do, and nothing runs for the person before they said yes. A key or an address of
Bragnan inside the sandbox would break both, since a program reads pages that strangers wrote, and runs when nobody is there.

## Decision
- **A program calls the assistant's own tools**, by their names and with their arguments: `bragnan.use("find_rows", table="Books")`. A model knows them already, and there is not a second way to do each thing.
  They give it data instead of sentences.
- **Only a short list of them**: read and fill a table, read, create and change tasks, find, read and write text files, read the calendar and add to it, read from a connected API and send to it. Never what deletes
  for good, pays, opens the vault, or changes settings, permissions or automations.
- **Each use is declared by the version and approved with it**: which tool, on which table or API, and for an API that is changed, which operation. What leaves Bragnan says how many times
  a day. The card of the version lists them in plain words. Everything else is refused to the program, with the reason. A version that uses more than the one that runs waits for the person, even
  if they let the next ones run without asking (ADR-0187).
- **No network, no key, no address.** The program writes its question in a file of its own folder; the worker, which started it, reads it, does it with the rights of the owner, and writes the answer beside it. The keys
  of the APIs stay in the vault.
- **The rules of the person still hold**: a tool they blocked, their role, a check they wrote and the stop of the assistant all refuse. What would ask runs, since it was approved with the version, unless it is of the
  kind that asks every time: that is never for a program.
- **What it did is seen.** Each run that used something is a request in Activity, with a step for each use, and the history of the automation leads to it.
- **A test reads for real and changes nothing.** What the program would have changed or sent is listed under its test, for the person who approves it.
- **It is never done twice.** A program that uses Bragnan runs in a job of its own, once. If the server stops meanwhile, the history says that it was interrupted.

## Alternatives considered
- **A token of the API for the program.** Rejected: it would open everything the person can do, to code that reads what strangers write, and would have to reach Bragnan over the network.
- **A small API made for programs.** Rejected: a second way to do each thing, with its own rules to keep the same as the first.
- **Asking at each use.** Rejected: at two in the morning nobody answers. The version is what is approved, as for its sites.
- **All the tools of the assistant.** Rejected: a version may stay for years, and goes on working only if what it calls stays the same. A tool is added to the list when somebody needs it there.

## Consequences
- `automation_scripts.uses` holds what a version declares, with the id of the table or of the API: another name changes nothing.
- A run may use Bragnan 200 times, and an answer is 1 MB at most. A version declares 12 uses at most, and what leaves Bragnan 100 times a day at most.
- A program that reads something of the person and also lists sites could send the first to the second. The card says so.
- What a program reads from a service or a file counts as outside content for the assistant that it wakes (ADR-0039).
