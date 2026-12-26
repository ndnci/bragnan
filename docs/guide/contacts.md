# Contacts

Connect your address book, and Bragnan finds the address or the number of the people you name: "write to Zoé that I will be
late", "what is the plumber's number?", "who do I know at Harbour?". It only reads: nothing is ever changed in your address
book.

## Connecting an address book

**My Bragnan → Contacts**:

- **Google** and **Outlook**: you sign in there and allow Bragnan to read your contacts, and nothing else. These buttons are off
  until an administrator sets up the sign-in ([Contacts, for administrators](../operations/contacts.md)); the page says so.
- **iCloud or CardDAV**: choose iCloud, Fastmail, Nextcloud or another server, then give your user name and an **app password** made
  at the service (the page says where). Bragnan checks them before it keeps anything.
- **vCard file**: the `.vcf` file that a phone or an address book exports. It is read once: **Give a new file** brings it up to date.

You can connect ten address books. Each one is read again every six hours, and **Read again** does it at once.

Below, **What is in them** finds people as your assistant does: a part of a name, an organization, a job, an address or a number. Accents
and capitals do not count, and a number is found however it is written.

## With your assistant

Name somebody, and it looks there by itself before it asks you for an address. When several people match, it asks which one. An
email still waits for your approval, with its recipient, as always.

In a terminal:

| Command | What it does |
|---|---|
| `bragnan contacts zoé` | finds somebody |
| `bragnan contacts books` | your address books, and how they are |
| `bragnan contacts import phone.vcf` | reads a file; `--into <address book>` replaces an earlier one |
| `bragnan contacts sync <address book>` | reads one again |
| `bragnan contacts remove <address book>` | takes one out of Bragnan |

## When it no longer works

The card of the address book says why. When a sign-in ended or a password is refused, Bragnan does not insist: sign in again, or
give the new app password with **Edit**. For anything else, it waits longer after each failure and stops after a few days, until you
press **Read again**. The contacts it already read stay.

## What is kept

Names, organizations, jobs, addresses, numbers and birthdays, for you alone: nobody else on this instance sees them, not even in a
shared space. Photos and notes are left out. Passwords are kept encrypted. **Remove** takes the address book and all its contacts out of
Bragnan; nothing changes at the service.

They are not put in your [memory](features.md): Bragnan looks somebody up when it needs to, and what it finds goes to the model that
answers you, as the rest of your request.
