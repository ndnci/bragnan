# ADR-0271: Working together in a shared space

- Status: Accepted (2026-12-30)
- Completes: ADR-0067 (spaces), ADR-0221 (a group of a chat app tied to a space)
- Uses: ADR-0003 (row-level security), ADR-0118 (private requests), ADR-0157 (switches), ADR-0189 (live), ADR-0257 (instructions)

## Context

A shared space held files, tasks, tables and knowledge, and nobody could speak to Bragnan there together: each member asked alone, and
the others saw neither the question nor the answer. People asked to work with several others as they do alone.

Every request, message and step belongs to one person, and some three hundred queries rely on row-level security to keep them so. Many
have no filter of their own. Letting the members of a space read the rows of the others would have widened all of these at once.

## Decision

### Nothing that exists is opened

**A thread ties conversations together; it does not hold any.** `space_threads` has a title and a space. Each member who writes in it has a
conversation of their own, tied to the thread, which only they can read, as every conversation. What the others may know of it is given by one
function of the database, `app_thread_said`: who asked, what, the answer, the names of the files and the state. It checks that the caller is in
the space. The policies of the conversations, the requests and the messages do not change.

The space that was open when somebody asked (`asked_in`) never makes a request readable by others: requests of before have it too.

### It works with what the space shares

Everybody reads the answer, so nothing of who asks may be in it. Such a conversation is private and blank (ADR-0118), as in a group tied to a space:
the tools are named one by one, their database is that of the space alone (`Db::within`), and nothing is learned from it. The tables of the space are
added to what a group has. Unlike a private request, it stays until somebody deletes it.

What the others said is shown to the model between quotes, as data. A request that has it counts as having read content from outside, so what
goes out of Bragnan is asked first.

### Who reads it is said before it is sent

On the home screen, a label over the message box says who reads what is being written. **It says "Only me" until the person says otherwise**: a space is
often open for its files, and what is written then may be personal. In the conversation of a space, the label is there and there is nothing to
choose. A conversation cannot be made readable afterwards, and one of a space cannot be gone on with from the home screen, where nothing would say
that others read it.

A file goes with a message only if it is in the space. The app puts there those that are attached.

### Each request is its author's

Their model, their limits, their role, their approvals. The others neither stop it nor answer what it asks: they see that it waits for its
author. A message is not said in other words afterwards, because the others have read it.

A member writes; somebody who only reads the space reads. The database refuses the rest, whatever the program asks. Who leaves the space reads nothing more
of it at once.

### Automations answer there too

An automation that asks something (`agent_run`) can answer everybody in a space (`for_space` in its settings). It has one thread, where each of its runs asks its
request: the rules above apply as they are, since a run is a request of its owner. It works with the space alone, and the owner pays.

- **Every member is told**, on the channels they chose for their notifications, unless they say no, automation by automation: it is made to be heard,
  while a talk between the others is not. The choice is each member's own, its owner's too, and is kept with the automation: it can be made before the first answer, and lasts
  when the conversation is deleted. When it speaks only if something is new and nothing is, the run is in the
  history of its owner, and nowhere else.
- **Its owner alone changes it.** The members see its name, whose it is, when it comes and where it answers, through `app_space_automations`; not what words
  or which service it waits for. An owner or an administrator of the space pauses it, because it speaks to everybody there; its owner is told, and
  alone turns it on again.
- **A person makes that choice on the screen.** The assistant gives the link and cannot make one of these by itself: it would write to several people in the name of one.
- **What its trigger or its program brings there is what its owner chose to bring.** An email it follows, or a table of theirs that its program reads (ADR-0290),
  was approved by them for that automation. The assistant itself still works with what the space shares, and nothing else.
- Whoever leaves the space, or may no longer write in it, answers nobody there: the run fails, and the automation pauses after some, as any that fails.

### Deleting

Whoever began a thread, and the owners and administrators of the space, delete it for everybody. The conversations it tied become private ones that nobody goes
on with, and the usual sweep takes them. What somebody wrote goes with their account, as the privacy page says.

## Consequences

- The steps, the sources that were read and the cost stay with whoever asked.
- A view that reads by itself is still in the answers of the others, and buttons do nothing: they would work with the rights of who looks.
- A backup of one's own data does not hold these conversations, as it holds no private one. That of the instance does.
- Two members who ask at the same time are answered side by side.
