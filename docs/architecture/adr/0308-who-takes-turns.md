# ADR-0308: Who takes turns: names, accounts and groups

Status: Accepted · Date: 2027-01-02 · Amends [ADR-0304](0304-habits-turns-and-pictures-of-this-day.md), completes [ADR-0270](0270-pages-shown-to-others.md), [ADR-0068](0068-subjects-reminders-and-alerts.md)

## Context
ADR-0304 made the people of an order names, and nothing else: a child or a neighbour takes a turn too. That leaves two things out. Somebody who has an account here is never told that their turn came, which is most of the use of such a list. And a list of names written once is wrong as soon as
somebody moves in, or leaves the team.

## Decision
- **A line is a name, or an account.** An `@` in the form opens a list of people by section: those who can open the page, then those of each shared space that the person and the owner of the page are both in. Names without an `@` stay what they were. The list is made by the database, which gives
  names and never an address, and only to who may change the page.
- **A group is followed, not copied.** "Everyone who can open this page" and "Everyone in this space" are kept as groups. Who is in them is worked out when the page is read, and kept by a job every quarter of an hour. Somebody who comes is put after the others; somebody who leaves goes; **the
  turn stays that of the same person**, by the rule that a change of the form already followed.
- **Somebody chosen by name whose account is closed, or out of reach, keeps their line and takes no turn** (`gone`): the turn goes to the next one, nothing is sent to them, and whoever arranges the page reads why, and takes them off when they want. Accounts are closed, never erased, and a page can be
  shared again: they then have their place back. Somebody who came with a group leaves with it. When nobody is left, the widget says so.
- **A person is a badge with their picture**, in the form, in the list an `@` opens and in the widget; a name alone has its initials. The server gives the pictures with the page, by the rule of ADR-0067: one sees the picture of those one shares a space with, and the initials of the others.
- **Whoever can open the page reads the names**, as they read those that are written by hand. The form says so before the group is chosen.
- **A person is told of their turn once**: in the morning of its first day where they live, or at once when a press of somebody else gives it to them. Never for what they just did themselves. It is a notification of a kind of its own, which each person sends where they want, or nowhere, in their
  settings. Under the widget, they turn it off for this one alone, and on again. That choice is theirs: nobody else sees it, nor changes it.
- **Somebody who is named and cannot open the page is told too**, without a link that would lead nowhere.
- **The assistant asks first**: naming accounts makes a message go to somebody else. It is the same question as for a page that others see.

## Considered
- **Names in a text, one per line**, as the first version of the form had them: an account looked like a word somebody had typed, and nothing showed that theirs was closed.
- **Keeping the turn of somebody whose account is closed**: the bins would wait for a person who never comes.
- **Copying the people of a group when it is chosen**: nothing to follow, and wrong by the next month without anyone noticing.
- **Writing the group only when somebody joins or leaves**, by a trigger: the rule that keeps the turn would have to exist a second time, in SQL.
- **Working the group out only when the page is read**: with nothing kept, somebody who joined would be put in the order again from the old one at each look, and never get a turn.
- **Telling the day before**: a turn that is exchanged in between would have told the wrong person.
- **Removing somebody from the order when they turn the messages off**: not wanting a message is not refusing the chore.
