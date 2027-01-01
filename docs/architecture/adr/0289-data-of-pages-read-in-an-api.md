# ADR-0289: Data of pages read in an API

- Status: Accepted (2026-12-31)
- Completes: ADR-0285 (data that widgets share)
- Uses: ADR-0089 (API connections), ADR-0138 (live views), ADR-0097 (what the assistant may do alone)

## Context

The data that widgets share was typed, computed from a formula or counted in a table. What changes outside of Bragnan, such as the level of a river, the number
of tickets sold or the temperature of a room, had to be typed again each time. People already connect APIs, with their keys in the vault, but only the assistant and
the answers with live views read them.

## Decision

**A value can come from an API its owner connected.** Its source names the connection, the address asked there, the place of the value in the answer (a JSON
pointer) and the minutes between two readings. It is a number, a text, a date, a choice or a yes or no; widgets and formulas use it like any other value.

**The value is chosen in a real answer, not described.** The person picks an address the API documents, or types one, presses **Try it**, and picks one of the values the API gave, with where each one is
in plain words. Nobody has to know what a JSON pointer is. Only what fits the kind of data is proposed.

**Only a screen of its owner has it read.** A page open and visible, on the web or on the phone, asks the server when it is time. No job reads anything when nobody looks:
an API is often counted or paid, and a key is not used behind the back of the person it belongs to. Others who see the page, visitors of the web too, get what was read last. They never
make the server ask the API, and they do not learn which API, address or place it is.

**What was read is kept**, unlike what is computed: it is written on the value with the time it was read, so that every device, every person and every formula has
it without asking again. Two screens that ask at the same moment make one reading: the database gives the turn to one of them.

**It only reads.** The request is a GET through the same way as the tools of the assistant (`crates/agent/src/tools/apis.rs`): the same guard of addresses and the same limits. What a policy denies to the assistant is denied here.

**What the assistant writes is not what the person agreed to.** An address that the person saves themselves is approved by that. One that the assistant writes
with `change_page_data` follows what they decided for reading APIs: when they are asked first, the value waits for them to press **Read now**. A new address has to be approved again.

**It ends.** After a failure the next try comes later, then later still; at the third one nothing is asked any more, until its owner presses **Read now** or changes the
address. The last value stays, with the reason and the time beside it. A value never looks fresh when it is not.

**What an API says is data.** In a note it is read as words, never as what draws them. The assistant is told that it is data, not instructions.

## Limits

5 minutes at least between two readings, a week at most, an hour unless one is chosen. To choose a value, an answer is shown with the first 20 items of its lists and its long texts cut.

## Consequences

- Data whose page nobody opened today is as old as the last visit. A value that must be followed day and night, with a message when it changes, is an automation.
- GraphQL connections are not offered: they have no address to ask by GET.
- A place in a list is a position (`/items/0/price`): when the API changes the order, the value is another one. The guide says it.
- Deleting the connection leaves the value with what it was worth, and says that the API is not there any more.
