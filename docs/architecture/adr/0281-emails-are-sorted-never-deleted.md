# ADR-0281: Emails are sorted, never deleted

Status: Accepted · Date: 2026-12-31 · Amends [ADR-0021](0021-email.md)

## Context
The assistant found, read and drafted emails, and could change nothing in a mailbox. Asked to archive ten newsletters, it answered with a list and
left the work to the person. The guide already said that it sorts mail.

A mailbox is also where strangers write. Whoever sends an email chooses its text, and an email can ask for another one to disappear: the alert of a
bank, for instance. And emails that are gone cannot be made again.

## Decision
- **One tool, `mail_tidy`**, for up to fifty emails of a folder: archive, trash, another folder, read, unread.
- **Emails move once the person has seen which ones**: the sender and the subject of each, read from the mailbox at that moment and not from what the
  model says. They are written on one line, without characters nobody sees. If an email is not there, or the mailbox does not answer,
  nobody is asked and nothing moves.
- **Marking read or unread asks nothing**, even after an email was read: it stays in the mailbox, and one click undoes it.
- **Nothing is deleted for good.** There is no action for it, and none empties the trash. That stays in the email service.
- **The folders are those the server names for a purpose** (RFC 6154), or the usual names. Without a trash, the assistant is told the names
  of the folders and chooses with the person; it never deletes instead. Without an archive, a folder named Archive is made.
- **An email moves with `MOVE`** (RFC 6851). Without it, it is copied, and then this very message is taken out of the first folder (`UIDPLUS`,
  RFC 4315). A server with neither could only remove everything that any program marked as deleted there: moving is refused.
- **Names of folders are read and written as people do**, whatever their letters: IMAP has an encoding of its own for those that are not ASCII.
- After a crash, a move is done when none of the emails is in its folder any more, and marks are read back. Otherwise it is
  reported as uncertain, and not done again.

## Alternatives considered
- **A tool for each action.** Rejected: every definition costs tokens at each request, and the arguments are the same.
- **Asking for each email.** Rejected: nobody reads the tenth question.
- **Asking about marks too.** Rejected: a question about something harmless teaches people to say yes without reading.
- **Rules that sort new emails by themselves.** Not here: an automation can already look at new emails and use this tool.

## Consequences
- A person who lets the assistant act freely, or allows this tool for good, lets it move emails without a question. They find them in the folder
  the step names.
- An email that moves gets another number in its new folder: the assistant looks for it again before it puts it back.
