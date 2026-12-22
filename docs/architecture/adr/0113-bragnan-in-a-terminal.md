# ADR-0113: Bragnan in a terminal, on the person's computer

Status: Accepted · Date: 2026-12-22

Applies the rule of ADR-0111 (everything everywhere).

## Context
`bragnan` was a program of the server: it needs its database and its keys, and administers the instance.
Nobody could talk to their assistant from a terminal, send it the output of a command, answer an approval or
edit a file without a browser. The pairing of devices already knew a kind `cli`, with no program to use it.

## Decision

### A program of its own
`crates/terminal` is a client of the HTTP API and nothing else: no database, no key of the instance, no
model. It is one small file for the person's computer, published with each release for Linux and macOS, and
called `bragnan` there. The server keeps its own `bragnan`, inside its container; the two never
meet on one machine unless someone installs the client on the server, where it is a client like anywhere else.

### Paired like a phone
`bragnan pair` takes the link or the code that My Bragnan, Sessions shows. The instance first proves its key by its
signed document (Ed25519), as for the phone; with an address and a code typed by hand, the person compares
the fingerprint. HTTPS only, except to this same computer. The device has its own session, seen
and closed in Sessions. Its tokens are in one file that only the person can read; a refresh token works once, so two
terminals refresh one after the other, under a lock.

### What it does
- **Talk**: `bragnan` alone opens a conversation; `bragnan ask "…"` asks once and prints the answer, with what a pipe
  gives it. The actions show as they happen, approvals are asked where one writes, questions with choices take
  a number.
- **Requests, inbox, memory, files, tasks, settings, and the settings of the instance** have their commands.
  `files edit` opens the person's own editor and saves a new version, refused when the file changed meanwhile
  (ADR-0110).
- **Everything else** goes through `bragnan api`, which finds and calls any operation of the instance from its own
  OpenAPI document, and `bragnan open`, which opens any screen.

A table says, for each screen of the app, the command that does the same (`crates/terminal/src/places.rs`). A test
compares it with `contracts/app-routes.json`: a new screen without its line fails.

### The same answers
Views become text with `crates/views`, as in emails, in the person's language. Commands, help and messages are in English,
like those of the server's program. `--json` prints what the instance answered, for scripts.

What comes from a model, a web page or a file name never drives the terminal: control characters are removed from
all that is printed.

## Consequences
- The assistant knows the terminal like any other feature, and can say which command does what.
- Passkeys, the camera, drawing by hand and payments need a screen: their line opens it.
- No binary for Windows yet: the program compiles there, but nobody tried it.
