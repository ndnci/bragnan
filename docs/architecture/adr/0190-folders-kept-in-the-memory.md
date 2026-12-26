# ADR-0190: Folders kept in the memory

- Status: Accepted (2026-12-25)
- Amends: ADR-0072 (what a drive holds may now enter the memory by itself, from the folders a person chose)
- Uses: ADR-0127 (nothing is tried without an end), ADR-0157 (a switch for each feature)

## Context

The assistant reads a drive when a request needs it, file by file. It does not know what the drive holds: a question about a
contract finds nothing unless the person says where the contract is. Documents added to the memory are found and quoted, but each one
is added by hand, and the copy grows old as soon as the file changes.

## Decision

### A folder the person chooses

In **Memory → Documents**, a person chooses a folder of one of their drives. Its documents, and those of the folders inside, become
ordinary documents of their memory: same reading in a process of its own (ADR-0099), same search, same quotes, same **Forget**. Nothing
is read before a folder is chosen, and no folder is suggested as already chosen.

Only the person's own memory receives them, also from a drive that somebody shares with them.

### Looked at again, not watched

Every 6 hours the folder is listed again. A file whose size or date changed is read again, and the new version takes the place of the
one before. The services have ways to say at once that something changed; each is different, some need a public address, and WebDAV and
S3 have none. One way for all of them is enough for documents.

A look reads 25 documents, and the next one comes five minutes later while some are left: a large folder does not fill the queue, nor
the person's budget for embeddings, in one go.

### Bounds

20 folders for each person, 500 documents and 500 MB for each folder, 25 MB for each document, 8 folders deep. What is beyond is said on
the card. Pictures are left out: each would be read by a model that sees (ADR-0160), and folders are full of them. Hidden files and folders are left
out too: they are those of programs.

### What leaves

A file that is no longer in the folder is forgotten a day later, not at once: a file being moved, or a drive that lists half of what it
holds, must not empty the memory. When a folder holds more than is kept, nothing says what is gone, and nothing is forgotten.

A document that the person makes Bragnan forget does not come back, even when its file changes. One that was in the memory before the folder
was chosen is not the folder's, and stays when the folder goes. When a folder is removed, the person says whether its documents stay.

### When it fails

A look that fails is tried again later and later, nine times over about three days, then no more: the card says why, and **Check now** starts
over. “Remember nothing for now” is not a failure: the folder waits.

## Consequences

- What a drive holds is copied into the instance, for the folders a person chose: the copy follows the rules of the memory (row-level
  security, export, deletion with the account).
- Documents from a drive are outside content, as any document of the memory: they reach a model as data, never as instructions.
- A restored backup brings back the documents and not the folders: a person who restores the instance elsewhere chooses them again.

## Considered

- **Searching the drive at each question**: slow, by the words of a file's name for most services, and nothing to quote.
- **The whole drive at once**: a cost and a copy that nobody asked for. It stays possible, with a warning.
- **Forgetting at once what is gone**: one bad answer of a drive would empty the memory, and reading it all again costs.
