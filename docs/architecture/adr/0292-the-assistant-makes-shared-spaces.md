# ADR-0292: The assistant makes shared spaces and invites people

- Status: Accepted (2026-12-31)
- Uses: ADR-0067 (shared spaces), ADR-0097 (how much the assistant does without asking), ADR-0039 (content from outside), ADR-0099 (what a request for approval shows)
- Completes: ADR-0283 (accept everything in a conversation)

## Context

"Make a space for the book club, invite Sam and Kim, and put a table of the books there" is one wish. The assistant could only do its last part, and in the
personal space of the person: a table that nobody else saw. Making a space and inviting somebody were left out on purpose, with the reason "who can come in, and
how: a page that tricks the assistant must never touch it".

That reason holds. What changes is how it is answered: the person decides each time, with the names under their eyes, instead of doing the work themself.

## Decision

**Three tools.** `list_spaces` reads the spaces, who is in each and who has not answered. `change_space` makes one, with the person alone in it, or renames one.
`change_space_people` invites, changes a role, removes and cancels an invitation. A new table takes a `space`.

**Who gets in, or out, always asks.** `change_space_people` stands with what only the person answers: no setting of the instance, no permission kept for later and no
"accept everything" does it for them. The request for approval has one line for each kind of thing: "Invited as members", then the addresses. It is made from
the same plan as the action itself. What cannot be done is refused before the person is asked.

**With the role of the person, never more.** The same functions as the screen do the work. Only those who run a space choose who is in it, and the assistant makes nobody an
owner. It does not change the place of the person themself, and does not delete a space.

**The link never reaches the model.** Whoever holds the link of an invitation gets in. It goes in the email of the instance and nowhere else: not in the answer, the steps or the
logs. Without an outgoing email, the assistant says so, and the person takes the link on the screen.

**Not from an automation.** What runs without the person makes no space and invites nobody. It suggests it.

## Consequences

- An address written in a page or an email can end up in such a request. The person sees it before anything leaves.
- An invitation that asks costs one click, even where the assistant is free everywhere else.
- An email is sent once at most: after an interruption, the invitation is on the screen, with a button to send its link again.

## Rejected

- **Giving the link to the model**, for it to write a nicer email: a key in a conversation is a key that is read, kept and searched.
- **Letting an instance turn the question off.** Somebody who should not be there reads everything in a space, and taking them out does not take back what they read.
- **Sharing pages by the same tool.** Only the person shares a page (ADR-0270).
