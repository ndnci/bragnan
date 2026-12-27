# ADR-0218: Notes name each other by the name of their file, and comments stay beside a file

- Status: Accepted (2026-12-26)
- Uses: ADR-0110 (the assistant writes text files in Files, each change is a version)

## Context

People keep notes in Files as Markdown, and Bragnan writes some for them. Nothing linked one to another: finding what was written around a subject meant
searching again. In a shared space, saying something about a file meant writing in it, or in another app.

## Decision

### The name of the file, between double brackets

`[[Trip to Porto]]` is the form that note apps already share, so notes brought from elsewhere work as they are, and a file that leaves
Bragnan still says what it means. An address with an id would survive anything, and nobody could write it by hand.

- A name is compared without its case nor `.md`. It leads to a file of the same space: the one in the same folder first, then the last changed.
- Names are read when a version is saved, and kept with that version. Going back to a version needs nothing more. Files saved before are read by the
  worker, a few at a time; one that cannot be read is tried a few times, then left.
- **A former name still leads to its file**, unless another file has taken it. The alternative, writing the new name in every note that has the old one,
  would make a version of files that nobody touched, some of them written by others.
- What is in code is not a name.

### Comments beside the file

A comment is a row of the database, never text in the file. It works on a picture or a PDF as on a note, it changes nothing for whoever downloads the
file, and it needs no version.

- It is about the whole file, or about words of it, which are kept as they were. When the file changes, the words are looked for again; when
  they are gone, the comment stays and the screen says so. Following a place through every change would need the editor to track it, and says
  nothing about files changed on a computer.
- Answers have one level. A discussion is settled, not archived: it can be opened again.
- Whoever reads the file reads its comments; whoever may change the file writes them. Only the author changes or deletes one.
- Whoever added the file, and those who wrote in the same discussion, are told, as long as they are still in the space.

### The assistant

It follows the links and reads the comments without asking, as it reads the files. Comments are outside content. Writing one asks first, since others
read it under the person's name, and the comment says that it came from their assistant.

## Consequences

- On by default (`linked_notes`): nothing leaves the instance and nothing changes in a file. Off, double brackets are only text, and what was written
  stays in the database.
- Two files of one name in one space: a link leads to one of them only.
- Share links show neither the comments nor what names a file.
- Writing in the same note at the same time is another decision (ADR-0219).
