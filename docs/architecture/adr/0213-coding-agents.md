# ADR-0213: Coding agents, in both directions

- Status: Accepted (2026-12-26)
- Uses: [ADR-0144](0144-bragnan-on-your-own-computer.md) (Bragnan on a person's computer), [ADR-0157](0157-what-is-on-or-off.md) (what is on or off)
- Completes: [ADR-0113](0113-bragnan-in-a-terminal.md) (Bragnan in a terminal)

## Context

Many people already have a coding agent on their computer: Claude Code, Codex, Copilot CLI, OpenCode. They signed in to it, and it knows how to work in a
project. Two things were asked for: that the assistant can give it work ("repair the test of my site"), and that Bragnan can be talked to in a code
editor.

The Agent Client Protocol (ACP) does both. It is what editors speak with coding agents: a program started by another, one JSON message per line on its
input and its output. Its version 1 is stable; version 2 is a preview.

## Decision

### The assistant gives work to a coding agent

**One tool, `computer_code`**, which names a computer, an agent, a folder and the work. It becomes one order of ADR-0144, `code`, signed, sent, checked and
written in the journal like the others. It is a critical action: it asks each time unless the person chose otherwise for that agent.

**The person's own agent, and their own account.** Bragnan installs none and offers no sign-in. Some makers do not let another product offer theirs. It
starts the program it finds under its usual name, as the person would, and what it uses is counted on their account.

**Allowed on the computer**, for one agent at a time, like a folder or a program. It works only in a folder that Bragnan may change. The order carries the
name of the agent and never a command: what is started, and with which arguments, is a list in `crates/computer/src/agents.rs`.

**What it asks is answered on the computer.** Reading and changing files of its folder is what the person accepted. A command, an address, or a file
elsewhere is asked in the window of the computer, with the whole command. The person may let an agent start commands by itself; this no longer holds once
the request has read something from outside. "Always" is never answered to an agent: it would decide by itself what that covers.

**The settings of a project are asked about first.** A project can hold settings that an agent follows and that start commands by themselves (hooks, servers).
Some agents skip their own question when they are started by a program. Bragnan asks once, and again when these files change.

**It is not held.** The protocol passes questions on, it is not a sandbox: an agent that does not ask does as it likes, with the rights of the person. This is
said where it is allowed, on the card of the tool and in the guide. Bragnan starts those that have several modes in one that asks.

**Its answer is outside content.** It may come from a file it read. The assistant gets it as data, and says what nobody checked.

**One work at a time on a computer**, 40 minutes at most. Other orders for this computer wait. It remembers nothing of the work before: the task
says it all.

**Off by default**: it can change a whole project, and it costs on another account.

### Bragnan in a code editor

**`bragnan acp`**, in the program people already have for their terminal. The editor starts it; it speaks with the instance of the person as `bragnan ask` does. A
conversation of the editor is a topic of Bragnan, found again on the web and on the phone.

**It uses nothing of the editor.** Reading and writing files or running commands through the editor would be a second way into the computer, without the choices
of ADR-0144. Bragnan works on this computer only where it was allowed to. The files that the person puts in a message are sent with it.

**What cannot be undone is not approved in an editor.** An editor can be set to say yes to everything by itself. An ordinary question can be answered there,
for this time only. A critical one is answered in Bragnan: the editor shows the link and waits.

**No switch.** It gives nothing that a paired terminal does not have already.

## A client of our own

The official Rust crate brings 81 packages, and starts and stops programs in its own way. Bragnan already stops a program with all that it started, on three
systems, and uses six messages of the protocol. A client of about 650 lines is less to follow than that. Version 1 is spoken; a program that speaks only
version 2 is refused with its reason.

## Rejected

- **Running the agent in the sandbox of the server**: it would need the project and the account of the person there.
- **Reading and writing files for the agent through the protocol**: optional, taken out in version 2, and the two most used agents do not use it. It would look like a
  limit without being one.
- **Installing the agents from their registry**: a program that downloads and runs others is another decision, with its own risks.
- **Going on with a work across orders**: an agent kept open for days on a computer that is turned off and on again. The task says what was done before.
