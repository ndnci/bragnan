# ADR-0144: Bragnan on the person's own computer

- Status: Accepted (2026-12-24); files and programs are built; the screen, the mouse and the keyboard are in ADR-0147
- Completes: ADR-0009 (tools ask), ADR-0039 (outside content), ADR-0097 (autonomy), ADR-0113 (the terminal),
  ADR-0143 (the desktop app)

## Context

People ask Bragnan for what is on their own computer: find a file, rename a folder of pictures, start a program, say
what is on the screen, fill in a window. Bragnan runs on a server, and must stay unable to reach a computer by itself.
What can go wrong is worse than anywhere else in the product: a page read by the assistant could try to have a program
run at home, and an instance that was broken into would reach the computers of everyone.

## Decision

### The computer decides, always

What Bragnan may do is chosen **on the computer**, in a file only its person can change, and is checked there at each
order. The instance is told what was chosen, to show it and to propose the right tools; nothing it sends widens it.
Everything is off at first.

| Right | Choices |
|---|---|
| Files | a list of folders, each to read, or to read and change |
| Programs | a list of programs, by their whole path |
| Screen | off, or on (ADR-0147) |
| Mouse and keyboard | off, or on; always asked (ADR-0147) |

For each one, who asks: **the computer** (the first choice), **the app** (an approval in Bragnan, on the phone too), or
**nobody each time**, for exactly the folder or program that the person names.

### No open port

The computer opens the connection, over HTTPS, to the instance it is paired with. It waits for its orders on a stream of
events and sends each answer with a request. Nothing listens on the computer. One order runs at a time.

### A session that can do nothing else

A computer has a session of its own kind, `computer`. The authentication of every other route does not know it: it is
refused before any rule about roles is read, and a test asks every operation of the API with it. It reaches the four
operations under `/api/v1/computer`. Whoever steals it can read the orders of that computer and answer them, and
nothing of the person. A computer that has no other program of Bragnan is paired with a code of the kind `computer`;
one that has asks for that second session with the first, and both end together. Connected again, the session it had
before ends.

### Orders are signed

An order is a document (the computer, a number, what to do, its end, whether the person approved in the app, whether
the request read outside content) with the Ed25519 signature of the instance, whose key the computer pinned when it
was paired (ADR-0033). The computer refuses an order that is not signed by that key, that is for another computer,
whose number is not above the last it saw (kept on disk before it acts), or that has ended. A proxy, a copied stream or
an old order do nothing.

### The assistant asks, in every mode

The tools `computer_files`, `computer_change` and `computer_run` put at stake something no mode of autonomy answers for
(`Stake::Person` in ADR-0097). The app asks unless the computer will ask by itself, or its person chose "not each time"
there. The computer checks again: without the approval it wants, it refuses.

A question holds the whole order, or it is not asked: a path with a new line in it is refused, a character that shows
nothing is replaced by a mark, and a list too long to be read is several orders. The app, the desktop app and the
terminal make their question from the same place.

"Not each time" does not hold for an order that **changes** something once the request has read outside content
(ADR-0039): a page could have asked for it. Reading goes on: it changes nothing, and what is read on a computer is
itself outside content. Without that difference, the first file read would make every other one ask, and people would
learn to approve without reading. Several files that go together are one order, and one question.

What comes back from a computer (names, contents, output) is outside content: it never has the authority of an
instruction, and its size is limited.

### Seen, and stopped

- `stop` ends what runs, with every process it started, and refuses everything until the person starts it again, on the
  computer.
- A request stopped in the app lets go of its order, and the computer stops it. Whoever waits for an order says so
  every few seconds: without that, it is not given, and one that was given is let go. A worker that dies leaves nothing
  to be done later on somebody's computer.
- A program that starts says so. What the one before it had taken and not answered is closed: it is not known whether it was
  done, and it holds back nothing. A connection that opens again is not a start: what was taken goes on.
- The app says what each computer allows, whether it answers, and what was asked of it for 90 days, without the content
  of files. It disconnects it, from the phone too: ending the session closes the stream at once.
- The computer keeps a journal of its own. Each line holds the hash of the one before and the end is kept apart: a line
  changed or removed shows. An order whose line cannot be written is not followed. Refusals beyond thirty in ten
  minutes are counted, not written: an instance cannot push out of the journal what it did.

### Never as an administrator, never a shell

The program refuses to start as root or as an administrator. A program is started without a shell: a whole path and its
arguments, an allowed folder, an environment without the secrets of the person, a limit of time and of output. What it
leaves running ends with it. It is not held inside the allowed folders, which is said when it is allowed: a sandbox
would need rights of its own on each system, and would break most programs. One that is known to run whatever it is
given (a shell, an interpreter, `ssh`, `git`, `make`) can be allowed after a warning. Bragnan's own program cannot: it
chooses what is allowed.

### Files

A path is resolved whole, links included, and must be inside an allowed folder when it is opened, not only when it is
checked. What is deleted goes to the bin of the system.

Some places are refused inside an allowed folder too. A review showed that names are not enough: with the whole
home folder allowed, renaming `.config` was a way to the file of the rights. So the places count first: what Bragnan
keeps for itself, the settings of programs straight in the person's folder (unless that very folder is allowed), the
allowed programs. Nothing that is one of them or holds one is moved or deleted. Names come second, for keys and for
what starts by itself elsewhere; that list cannot be whole.

### Two programs

The desktop app, and `bragnan computer` in the terminal client for files and programs on a computer without a screen.
Both use `crates/computer`, and the page of the instance still has no command in the window of the app (ADR-0143).

### What this does not protect from

An instance that is broken into, or whose administrator is hostile, can do what the person allowed "not each time",
and can lie in what the app shows, an approval included. It can do nothing that was not allowed on the computer; an
allowed program, though, can do much more than its name says. The threat model and the guide say it.

## Stages

1. Files and programs (this change).
2. Seeing the screen, as a picture and as the text of the accessibility tree; the windows of password managers and the
   locked screen are left out (ADR-0147).
3. Mouse and keyboard, never in a password field and never with a value of the vault; off on macOS until the app is
   signed, because macOS forgets its permission at each update of an unsigned app (ADR-0147).

## Considered

- **A tunnel or a remote desktop program**: opens the whole computer to the server.
- **The rights kept on the instance**: whoever takes the instance takes the computers.
- **The session the computer has already**: it can do all that the person can; an order stolen there would open
  everything else.
- **A tool of the page through the window of the desktop app**: ADR-0143 gives that page no command, and it stays so.
- **"Not each time" lost for good after outside content, reading included**: the choice would then never be used.
