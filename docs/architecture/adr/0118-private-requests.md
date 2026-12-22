# ADR-0118: Private requests

- Status: accepted
- Date: 2026-12-22

## Context

A person sometimes wants to ask something that leaves nothing behind, like in a private window of a browser.
Bragnan had one switch for the whole account, private mode: nothing was remembered, and messages were
deleted after a day. It was in the Memory screen, had to be turned off again, still gave the model what was
known of the person, and left the answer in the log of the request, which nothing deleted.

## Decision

**A conversation is private, not an account.** `conversations.private` is `with_memory` or `blank`, chosen in
the menu beside the send button and fixed for the life of the conversation. What follows in it is private
without saying it again; leaving it is starting another conversation.

- **With memory**: the usual context. The tools that write something down about the person (`remember`,
  `forget_memory`, `save_person`, `rename_topic`, `save_skill`, `improve_skill`) are not offered, and the
  store refuses what an agent would write all the same.
- **Blank**: the model is told what it is, the date, and that it knows nothing about the person. No name,
  language, time zone, memory, topics or skills. Its tools are a list of those that know nothing of the
  person (web, browser, programs, pictures), so that a tool added later is left out until someone puts it there.
  Files attached to the conversation can be read.

**Nothing is learned from it**: not filed under a topic, not embedded, not in the window of every request, Activity,
the history of the composer or the search. The approvals it asks for are in the inbox, or it could not go on.

**It can be found until it is gone.** A conversation that still exists and that nothing shows is one the person cannot
go back to, nor delete early. It has a card beside the sphere like the others (ADR-0094), which cannot be mistaken for
one: darker, dashed, with its icon, the time it has left, and a background that fades as that time runs out. A button
above the cards hides them (`cards_private`, kept with the account), and administrators can hide them for everyone
(`BRAGNAN_PRIVATE_LISTED`). "Put away" is "Delete now" there.

**It is deleted whole.** Some time after its last message (`BRAGNAN_PRIVATE_HOURS`: 1, 24, 168 or 720 hours, 24
by default, in Administration), a job that runs every five minutes deletes the conversation with its
messages, requests, steps, events, approvals and notifications. "Delete now" does it at once; what works is stopped
first. A test looks for a word of the conversation in every table of the schema, so that a table added
later cannot keep it unseen. What the request cost stays, without the request: budgets count it.

**Private mode stays** for the whole account, under the name of what it does, "Remember nothing for now", and deletes the requests of the messages it deletes.

## What it does not do

Said on the screen, since a private window has limits too:

- The provider of the model receives the messages. Only a model on one's own server avoids that.
- What is made or sent at the person's word stays: an email, a file, a picture. So do the files they attach, which
  are in their Files.
- A backup made while the conversation was there holds it until that backup is removed.

The assistant knows of private requests and can explain them. It cannot start one: the person decides
before writing.
