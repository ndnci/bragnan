# ADR-0160: Scans and photos are read by a model that sees

- Status: accepted
- Date: 2026-12-25
- Extends: ADR-0099 (documents read in a process of their own), ADR-0145 (which models see pictures), ADR-0157 (one list
  of what an instance can do)

## Context

A scanned contract, a photographed receipt or a letter sent by a scanner holds no text: its pages are pictures. Bragnan
answered that the document was empty. Putting an engine that recognizes characters in the server was looked at: the free
ones in Rust know the Latin alphabet alone, while Bragnan speaks 22 languages, and they lose tables and handwriting. Models that
see pictures read all of these, and small ones made for that run on the server itself: they are already in the
catalog of local models (GLM-OCR, 1.4 GB).

## Decision

- **Only the pages without their text are read from their picture.** A page with fewer than 40 letters and digits in the
  file is drawn; the others keep their text and cost nothing. A blank page is not sent.
- **Drawing is done where parsing is**: in a child process without network, environment or files, with one gigabyte and one
  minute, six pages at a time (`bragnan-worker pages`). The pages are drawn by `hayro`, which is pure Rust and forbids unsafe
  code.
- **The model is one the person already has**: a local one made for reading (its name says OCR) first, then the one that answers
  them if it sees, then the nearest that does. Three are tried at most, when one turns out not to see. With the local
  and private profile, nothing leaves the infrastructure of the person.
- **A page is data.** The model that reads it has no tool and no memory of anything else, and is told to follow nothing
  written on it. What it writes has the authority of any document: none.
- **It has an end.** 60 pages of one document at most; a busy service is asked once more, then the reading stops there. What
  was read is kept, and both the person and the assistant are told how many pages are missing and why.
- **It is counted.** Each page is reserved against the budgets before it is sent and recorded like any call. In a request, it
  counts for that request; for a document added to the memory, a request of its own (`reading`), kept out of the
  conversations, neither remembered nor learned from.
- **A document that could not be read can be read again**, once a model was added or a limit raised, without adding it again.
- **On at first**: the text of documents already goes to the models of the person, and their pictures say the same. An
  administrator turns it off for everyone in Administration, Features.
- **The phone scans paper**: page after page with its camera, put together as one PDF on the device.

## Consequences

- A model may misread a word or a figure. The assistant is told which pages were read that way, and the documents of the
  memory show it.
- A long document with a few pages of titles alone has those pages read too: a few calls, for a few words.
- The pictures of a web page or of an imported archive are not read: only files that somebody chose.
