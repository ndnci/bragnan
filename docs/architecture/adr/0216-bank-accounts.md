# ADR-0216: Bank accounts are read with a key of each person, and never written to

- Status: Accepted (2026-12-26)
- Uses: ADR-0127 (tries that end), ADR-0192 (address books, the same shape), ADR-0195 (second opinion), ADR-0197 (personal data hidden)

## Context

People ask their assistant about their money. The answer is at their bank, which speaks to authorized companies only, or in a file they save
by hand. Most services in between sell to companies: GoCardless takes no new account, Tink and TrueLayer refuse private persons, Powens and Salt
Edge want a contract. A program that people host themselves cannot rely on a contract that its authors would sign for them.

## Decision

### Three sources

- **Enable Banking** for the European Economic Area: free for a person who reads their own accounts, by redirection to the bank.
- **SimpleFIN Bridge** for the United States and Canada: paid by the person, by a token that they paste.
- **A statement file** (CSV, OFX, CAMT.053), for every other bank and for who wants no service in between.

`bragnan-bank` turns each into the same accounts and the same lines. Amounts are decimal numbers from end to end, never floating point.

### The key belongs to the person

The terms of Enable Banking allow an application to read the accounts of whoever made it, and nobody else's. There is therefore no
setting of the instance with a key for everyone: each person gives theirs. An instance that opens this to customers would need a contract of its own.

### Reading only

SimpleFIN and the account information service of Enable Banking cannot pay. Bragnan asks for nothing else, and has no code that would. The tool
`read_bank` only reads, and row-level security shows it the accounts of the person who asks, nobody else's. Private conversations that know nothing
of the person do not have it.

### What is kept

- The last four characters of an account number, taken before anything is stored. The number itself is not needed to answer.
- The lines and the balances, under row-level security for the person, not only for their organization. No file.
- The private key and the address that SimpleFIN gives, which holds a password, sealed by the vault. They are read by the server, never by the model.
- Lines are not put in the memory nor among the documents: they are looked up when a request needs them.

### Sums are made by the database

A model that adds sixty amounts makes mistakes. `totals` adds in SQL, by month, by shop or by account, one sum for each currency.

### Coming back from the bank

The person comes back with a state that was made for them, kept as a hash, valid for an hour and used once. It only counts with the session of the
person who left: an address sent to somebody else connects nothing. A permission that nobody came back to finish goes away by itself.

### Not insisting

A bank is read every eight hours, because many allow four readings a day without the person. Eight failures in a row stop it until the
person asks. A refusal that only the person can lift (a permission that is over, a subscription not paid) stops it at once.

## Consequences

- Off by default, sensitive and experimental: the tests use stand-ins of both services, and no real bank was read yet.
- Making a key at Enable Banking takes a person a few minutes and several pages. The screen says each step.
- With an online model, what is read to answer goes to its company. The screen, the guide and the switch say it.
- What a line says was written by whoever paid or was paid. It reaches the model as outside content.
- Banks of the United Kingdom are read by file only.
