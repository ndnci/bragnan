# ADR-0284: The terminal of the server asks like sudo, and takes files

- Status: accepted
- Date: 2026-12-31
- Completes: ADR-0263 (a terminal of the server in Administration)

## Context

The terminal of ADR-0263 was behind a form: the code first, then the terminal, and a code for every terminal, even two minutes after the one
before. It also had the limit of most terminals: no way to give the server a file that is on the computer or the phone in front of it.

## Decision

**The terminal is there from the start, and asks for the code itself**, on a line of its own, as `sudo` asks for a password.

- **A code is good for a while**, for the session that gave it: an hour unless an administrator chose something else (for each
  terminal, 15 minutes, 1, 4 or 8 hours). The setting is an instance setting like the others.
- **The manager keeps count, not the core.** It remembers when a session gave a code, in its memory only, and never goes past 8 hours,
  whatever the core asks for. That is how long one code already gave: a terminal lasts 8 hours at most. So a core that somebody took over gains
  nothing that it did not have with an open terminal.
- **It is forgotten sooner** when a terminal closes because nobody typed in it (somebody left their computer), when the key is replaced or
  forgotten on the server, when the session ends, and when the manager starts again.
- **No shell opens by itself**: while the code is good, one press of Enter opens it. Every terminal is told to everybody in charge of the
  server, and a page that opened one each time somebody looks at it would make that worth nothing.

**Files are sent to where the terminal is**: with a button, dropped on the terminal, or pasted when it is a picture.

- **They land in the folder of the program in front**, the shell most of the time, and their path is written on the command line, without
  Enter. A picture that was pasted or photographed goes to a temporary folder of its own: it is for a program to look at, not for the folder.
- **With the rights of who has the shell, and no more.** Where they cannot write, the file goes to their home folder, and the screen says so.
- **Nothing is replaced, and nothing is there by halves**: a file has another name until all of it came, then takes the first name that is
  free. One that would leave the disk with less than half a gigabyte is refused before it is written.
- **The size** is that of every other file sent to the instance (`BRAGNAN_MAX_UPLOAD_MB`), 2 GB at most.
- **It is written down**: the audit log has the path and the size, the log of the manager on the machine has who and when.
- A path that a terminal would take for something else (a folder named with a line break, for instance) is shown, never typed.

## Consequences

- With the terminal of one session, another terminal of the same session opens without a code for a while. Whoever does not want that chooses
  "For each terminal".
- An older manager does not know any of this: it asks for a code each time, and refuses files, until it is updated with the rest.
- Ctrl+V pastes, as everywhere else. The control character that it sent before can still be typed with the Ctrl key of the row of a phone.

## Considered

- **The protocols of terminals for files** (ZMODEM, `trzsz`): a program to install on the server, and one more thing to type.
- **Writing the file through the shell**, as Base64: slow, visible, and wrong as soon as something else than a shell runs.
- **A folder of its own for all files**: safe, and then the person moves every one of them.
- **Asking for the code again after some time in an open terminal**: `sudo` does not cut a shell either, and the 15 minutes without typing
  already end one that was left.
