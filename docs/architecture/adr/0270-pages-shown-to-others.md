# ADR-0270: Pages shown to others

- Status: Accepted (2026-12-30)
- Completes: ADR-0260 (pages people arrange), ADR-0202 (an app on the web)
- Uses: ADR-0075 (domains of an instance), ADR-0067 (shared spaces), ADR-0157 (features and their switches), ADR-0096 (what a role allows), ADR-0039 (content from outside)

## Context

A page was seen by the person who made it, and by nobody else. People asked for two things: to arrange one with others, at home or at work, and to show
one to anybody, such as the programme of a trip or the prices of a club. A page holds widgets of very different kinds. A note says the same thing to everyone.
"Tasks" or "Email" says what somebody has.

## Decision

**Two ways, one window.** "Share" opens a window with "With people" and "On the web". They are kept apart, because one is for people with an account
who are known, and the other for anyone.

### With people

**A page is shared with a person or with a whole shared space, to see it or to change it too.** Who can be chosen is the shared spaces of its owner and the
people in them: a person who shares no space with the owner is invited to one first. The list of everybody on an instance is shown to nobody. Somebody
who leaves the last space they had in common with the owner no longer sees the page.

**What is shared is the page, not what its owner has.** "Tasks", "Email" or "Health" on it shows each person their own. A table, an app or a picture shows to
those who may open it where it lives: sharing a page never opens a table. The words written on the page, in a note or a pinned answer, are seen by all.

**Its owner alone shares it, puts it on the web and deletes it.** Somebody who may change it adds, moves, changes and removes widgets. Those who only see it
have no button for it, and the database refuses them (row security, and columns that only the owner may write).

### On the web

**A page gets an address**, `/page/<name>-<random end>`, that anyone opens without an account, by the rules of an app on the web: the same address
for as long as it stays, a password kept as an Argon2id hash if its owner wants one, and tries counted by address of the visitor. It has a last day, or none.

**Only the widgets that say something by themselves are shown**: notes, pinned answers, tables, pictures, the weather, shortcuts, a clock, a countdown, a
timer. Each kind says it in `contracts/page-tiles.json` (`public`), and one that says nothing stays out. The window lists what visitors see and what stays out
before anything is published.

**Visitors see a copy**, made in the scope of the owner. It holds what is on the page and no more: the first columns and rows of a table, never a hidden
column, a formula or who wrote a row. "Follow my changes" makes it again when a visitor comes, once a minute at most whatever their number. Without it, the owner
is told that visitors see an older version, and shows them the new one with a button.

**Search engines are told not to list it, unless its owner says so.** A page with a password cannot be listed. The preview of a link gives the name of a page,
and nothing for one with a password.

**A page can have a domain of its own.** An administrator, who alone adds domains and proves them, keeps a verified one for pages. Whoever may put a page on
the web picks it from a list, never types one: a domain opens one page, at its root, and the database refuses a second. Everything else on that domain goes
to the main one, and nobody signs in there. Such a page is on an origin where no session exists, which is one more wall between what people write and the
accounts of the instance. The address on the main domain goes on opening the page, and is the one given when the domain stops leading to the server.

The web app decides, since it knows which domain has a page (`/api/v1/domains/allowed`, one question a minute for each name). The Caddy of the installer
therefore hands it the pages of every other domain, where it redirected them itself; what comes back from a sign-in elsewhere under `/api/` is still
redirected by Caddy, because it needs the cookies of the main domain.

**Off by default, and sensitive**, with the switch `public_pages`, for a role that may share by link. Sharing with people needs no switch: it opens nothing that
a shared space does not.

### The assistant

It says where to share a page and never does it. When it changes a page that others see at once, it asks first, every time: a text it read elsewhere cannot make it
write to somebody through a page.

## Not done

- No form on a public page, and no widget that acts, "Ask Bragnan" included: it would spend the money of its owner for strangers.
- No invitation by email to one page alone. An account of the instance is what says who somebody is.

## Consequences

- A new kind of widget is out of public pages until somebody decides that it says nothing of the person.
- A public page that follows a table shows its new rows. The window says that visitors see each change.
- Somebody invited to change a page changes what visitors see, when that page follows: they cannot put it on the web themselves, nor choose how.
- Deleting a page takes it away from everyone, and off the web (`ON DELETE CASCADE`).
