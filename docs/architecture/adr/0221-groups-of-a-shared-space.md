# ADR-0221: A group of a chat app can be tied to a shared space

- Status: Accepted (2026-12-26)
- Amends: ADR-0186 (groups and topics), which left this to another decision
- Uses: ADR-0118 (private requests), ADR-0003 (row-level security), ADR-0157 (switches)

## Context

In a group, the assistant answers only the person who connected it. A family or a team that already shares a space in Bragnan, with its files and
its tasks, wants to ask it there together: what is left to do on the boat, where is the insurance paper. Two questions had to be answered
first: whose memory answers whom, and what the people of the group who are not in the space may read.

## Decision

### Nobody's memory answers

A request written in such a group knows the files and the tasks of the space, the web, and nothing else. No memory, mail, calendar,
contact, saved login, skill, automation nor file of anybody: neither of who asks nor of who connected the group. It is a private request
without memory (ADR-0118) to which one space is added, so that what already holds for those holds here: nothing is learned from it, no list and
no search shows it, and it is deleted some time after its last message.

### The database enforces it, not the list of tools

The tools offered are named one by one (`group_space::TOOLS`), and those are given a database *within* the space (`Db::within`). Their
transactions carry the space, and `app_workspaces()` and `app_workspace_role()`, on which every rule about files and tasks rests, then answer for
that space alone. It only takes away: somebody who is not a member sees nothing. A tool that forgets to say which space it means, or a
model that is talked into naming another one, reaches nothing more.

### Each request belongs to who wrote it

Any member of the space whose own chat is linked is answered when they mention the assistant, answer it, send a command or press a button.
The request is theirs: their model, their spending limits, their role in the space, their approvals. A person who may only read the space changes
nothing in it from the group either. Commands about one's own things (`/tasks`, `/agenda`, `/usage`…) are not answered there: they are one
person's, and everybody would read them.

What others asked the assistant in the same topic during the last day, and what it answered, is shown to the model so that "and the second one?"
is understood: six exchanges at most, all of them already read by the group. It is quoted as data, and every such request counts as having read
outside content: what goes out of Bragnan is then asked first.

### Who decides, and what is said

The person who connected the group ties it, if they are an owner or an administrator of the space: everybody in the group reads the answers, so it is
for those who look after the space to say that its content may be read there. It is said before they confirm, and again in the group by `/here`. The
others can neither change it nor disconnect the group.

The assistant answers only when it is called, never every message. To anybody who is not in the space it stays silent, as before. When who connected
the group leaves the space, nobody is answered any more; when the space is deleted, the group is disconnected. It never goes back by itself to
being a group about one person's things.

### Off by default

The switch **Shared spaces in groups** is sensitive: it lets the content of a space be read by people who have no account. Turned off, the groups that
are tied stay so and are silent.

## Consequences

- What was said in the group before it was tied, or after it was untied, is another conversation: neither is continued in the other.
- Files sent in the group are kept in the space, in *From chats*, when their sender may write there; else among the sender's own files.
- The browser is not offered: it keeps the sign-ins of the person. Nor is leaving a task to the assistant, whose work goes on without the group.
- Members see in the app neither what they asked in the group nor what others asked: it is in the chat app.
- Only tried against stand-ins of the chat apps so far, like the groups themselves.
