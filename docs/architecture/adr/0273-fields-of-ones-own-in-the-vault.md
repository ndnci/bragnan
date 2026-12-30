# ADR-0273: Fields of one's own in the vault, and items made from another

Status: Accepted · Date: 2026-12-30 · Amends [ADR-0006](0006-vault-envelope-encryption.md), [ADR-0048](0048-vault-sources.md),
[ADR-0089](0089-api-connections.md)

## Context
The fields of an item are fixed by its kind, so that the screens, the imports and the assistant agree on them. Real accounts have more: an API with a
client ID and a client secret, a bank that asks for a customer number beside a password. People made two items for one account, or wrote the second value in
the notes, where nothing can use it and nothing hides it. Imports from other password managers left such fields out without saying so.

Two accounts at the same service differ by one or two values, and the second had to be typed whole.

## Decision
- **An item of any kind takes fields under names people choose.** They are encrypted with the others, as a list in the same document. Their
  names are also in clear, like the name of the item: a list, the header of an API or the assistant can say which one it means without opening the item. A name that looks
  like a key is refused.
- **A field has an id that does not change when it is renamed**, made from its first name: what uses it goes on, and an item read again
  from a password manager keeps its own.
- **They can be used wherever an item is**: in a header of an API, in a call of the assistant to a site, and in a field of a sign-in page. The assistant knows the names,
  never the values, and what comes back from outside is cleaned of them like of the rest. The fields of a card are not filled in a checkout: the ones it asks for are known.
- **A login, a key or a note can be made of such fields alone.** What needs the main key then says that there is none.
- **A copy is a new item that names the one it starts from.** The server takes from the original what the form leaves empty: no value goes through the browser, and nothing
  exists before **Save**. It is written in the history of the original. Shares and the APIs that use the original are not copied; a virtual card has no copy.
- **Imports keep them** (Bitwarden, 1Password, Proton Pass), read-only sources list them, and exports write them. A note of Bitwarden with a hidden field named `key`,
  which is how Bragnan exports an API key, comes back as an API key.

## Alternatives considered
- **A kind of item for each case** (an OAuth application, a bank). Rejected: there is always one more.
- **Encrypting the names too.** Rejected: every list and every choice of a field would open the item, and write it in its history.
- **Marking each field as secret or not.** Rejected: everything in an item is hidden until **Show**, its user name included, so the choice would change nothing.
- **Duplicating at once, then editing.** Rejected: a copy nobody finished would hold the same password under another name.

## Consequences
- The names are readable by whoever reads the database, like those of the items. The form says it.
- An item holds a limited number of fields. An import that finds more, or a value that is too long, says so on its line.
- An API still takes its main key from the key or the password of an item. One that wants only a field of one's own takes it in a header.
