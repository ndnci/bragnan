# ADR-0242: Files given to a page in the live view

- Status: Accepted (2026-12-29)
- Amends: ADR-0029 (live view and takeover), ADR-0052 (files uploaded by the assistant)
- Uses: ADR-0028 (the browser in the sandbox), ADR-0015 (files and their storage)

## Context

A person who takes over the browser could click, scroll and type, one line at a time. When the page asked for a file, a photo or a video,
nothing happened: the window that chooses a file belongs to the browser of the server, which has no screen and no file of theirs. The assistant
could put a file of Files in a page, 10 MB at most, and told the person to do the rest, which they could not do.

## Decision

**The live view asks in place of the browser.** The driver hears the page open its choice of a file and tells the live view: which site, one file or several, which
kinds. A panel names the site and offers the files of the device and those of Files. The site named is that of the frame that asks, not
the address at the top: a form inside another site says its own name. It is checked again when the file is given.

**Only for what the person pressed.** The driver keeps such a question only while the last thing done in the browser was done by a person. While the assistant drives,
a page that opens a choice of files gets nothing, and `upload` stays the only way, asked every time.

**A file is a stream, never held whole.** The API reads it as it comes, in parts of 2 MB, and the driver writes them on the disk of the browser's container, in `/files`,
where nothing else is. A driver message carries 4 MB at most, and the memory of the browser is for its pages. One browser holds 1 GB of
files, twenty at a time, and never leaves less than 2 GB free on the server. The limit of an upload of the instance applies too.

**Given together, or not at all.** The page gets its files once they all arrived. When one fails, or the person stops, what was sent is removed, and the page still asks.

**Text and files are pasted as anywhere else.** Pasting on the picture sends the text of the clipboard, 20,000 characters at a time, or its files when the page asks
for some. Files dropped on the picture do the same. Without a question of the page, the live view says to press its button first: a
file is never sent somewhere the person was not told.

The audit log keeps that files were given, and how many. Neither their names nor what was typed is written anywhere.

## Consequences

- A video, a scan or a set of photos goes from a device to a site without passing by Files, and without staying on the server.
- The browser of a request lives thirty minutes at most: on a slow connection, a file of 1 GB may not arrive in time.
- A page that wants a whole folder cannot have it. The live view says so.
- What a page puts in its own clipboard does not come back to the device. The phone app has no live view yet.
