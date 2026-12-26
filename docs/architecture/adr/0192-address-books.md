# ADR-0192: The address books of a person, read only

- Status: Accepted (2026-12-25)
- Amends: ADR-0071 (the calendars' connections also serve address books)
- Uses: ADR-0024 (sign-ins at Google and Microsoft), ADR-0039 (outside content), ADR-0127 (nothing without an end), ADR-0157 (a
  switch for each feature)
- Beside: ADR-0171 (one contact asked of the phone)

## Context

"Write to Zoé that I will be late" stops at the first step: the assistant has no address for Zoé, and the person copies it from
their address book. Bragnan keeps cards of people in its memory, but only of those the person talked about, with what matters
in a relationship (who they are, a birthday, notes). An address book holds hundreds of people and numbers that nobody wants
in a memory.

## Decision

### Connected like a calendar, in a connection of its own

A person connects Google (People API), Outlook (Microsoft Graph), a CardDAV server (iCloud, Fastmail, Nextcloud and any other)
or gives a vCard file. The code sits beside the calendars and shares their requests, their egress guard and the list of private
servers an administrator allowed (`BRAGNAN_CALENDAR_PRIVATE`): the same servers hold both.

The sign-in asks for reading contacts and for nothing else (`contacts.readonly`, `Contacts.Read`), in a connection apart from
those of email and calendars: taking one back leaves the others.

### Read only

Bragnan never writes in an address book. A wrong change there reaches every device of the person, and none of what people ask needs
it. A person who wants a card changed does it where the card lives.

### A copy, not questions to the service

The contacts are copied and read again every six hours: CardDAV cards only when their mark (ETag) changes, Google and
Outlook in whole, a few pages at most. The search is then the same for every service, finds a name without its accents, in any
order or nearly right, and a number however it is written. Nothing is sent to a service when the assistant looks for somebody.

Bounds: 10 address books for each person, 10,000 contacts in each, 20 addresses and 20 numbers for a contact. Photos and
notes are left out: nobody asked for them, and notes hold what people write for themselves.

### Never without an end

A service that fails is tried again after one hour, then after a delay that doubles, and is left alone after 8 failures, about five
days. A refused password or a sign-in that ended is not tried again at all: some services lock an account for that. The card
of the address book says why, and one press tries again.

### Not in the memory

Contacts do not become cards of People, are not embedded and are not given to the model with each request. The assistant looks for
somebody with `find_contact`, that gives ten contacts at most, framed as outside content: a card may come from a stranger's message.
A blank private request (ADR-0118) does not have this tool.

## Consequences

- An administrator turns the feature off for everyone (`contacts`, on by default): nothing is read any more, the tool is gone,
  and people can still remove their address books. Until a person connects one, nothing happens.
- Google asks the administrator to enable the People API and to add a scope that it calls sensitive.
- The contacts of a file are in the person's backups; those of a service are not, they are read again from it.
