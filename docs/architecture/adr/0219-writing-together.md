# ADR-0219: The editors of a shared file merge what is typed, and the server only passes it on

- Status: Accepted (2026-12-26)
- Completes: ADR-0110 (text files edited in place; each save is a version, never over a newer one)

## Context

Two people of a shared space who edited the same note worked one against the other: the second to save was told that the file had changed, and
had to choose one text. That rule protects what was written, and it stays. It does not let two people take notes in the same meeting.

## Decision

### Merging is done by the editors, with Yjs

Yjs (MIT) merges changes in any order and ends with the same text everywhere. It is loaded only when a file of a shared space is opened to be
edited. The alternatives were a server that puts the changes in order and corrects them (operational transformation), which needs the text
and its rules on the server, or a lock on the file, which lets one person write at a time.

The field stays the browser's own text field: typing, dictating, correcting and screen readers work as before. What is typed is compared with
the text before it, and only the difference is sent. While a word is being composed (an accent, a Chinese character), changes of the others wait.

### The server keeps bytes in their order

A file has at most one room. It holds a first change, the text of the version it starts from, and those that follow, numbered with the row of the room
locked, so that nobody sees one before the one it follows. PostgreSQL tells them to every API server, and each editor hears them by the same kind of
stream as an answer. No other service is needed. An editor puts all changes in one every 200.

The server does not read them: it checks who may be there, how large they are, and what they weigh in all.

### Saving stays what it is

One of the people saves, and the file has a new version, by the same way as before, with the same refusal over a newer one. The room then knows up to which
change it is saved.

- What nobody saved stays in the room for 30 days, and whoever opens the file later finds it. Saving by itself when the last person leaves would make
  versions that nobody asked for.
- When the file gets a version from elsewhere and the room holds nothing unsaved, the room gives its place to a new one. Otherwise people choose, as
  before.
- Two people who do either at the same moment do it once: the server decides with the file locked.

### Where the others are

Names and cursors pass through the server and are never written. An editor alone in its room says nothing.

## Consequences

- On by default (`write_together`), in shared spaces only: in a personal one, the text stays in the tab until it is saved.
- Up to 256 KB. A larger text is edited alone, as before.
- The phone app and the terminal edit alone. What they save is a version from elsewhere.
- A member's backup holds the file as it was last saved, not what is being written.
- A new package for the web app, `yjs`, with `lib0`.
