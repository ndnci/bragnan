# Bank accounts

::: warning Experimental
Reading a bank was tested with stand-ins of both services, not yet with real accounts. Compare what Bragnan says with the site of your
bank, and tell us what differs.
:::

Let Bragnan read your bank accounts, and ask about your money: "what did I spend on groceries in May?", "did my salary arrive?", "how much
went to subscriptions this year?". It only reads: nothing in Bragnan can pay or move money, and it never asks for the password of
your bank.

It is off at first. An administrator turns it on in **Administration → Features**, then each person connects their own accounts in
**My Bragnan → Bank**.

## Connecting a bank

There are three ways. The last one works for every bank and needs no account anywhere.

### A bank in Europe

[Enable Banking](https://enablebanking.com) opens the banks of the European Economic Area. It is free for your own accounts, and asks each
person to make a key of their own, once:

1. Open an account at Enable Banking, then create a **production** application.
2. In that application, give the redirect address that **My Bragnan → Bank → Bank in Europe** shows. It has to start with `https://`.
3. Activate the application by linking your bank accounts to it. Only the accounts linked there can be read.
4. Give Bragnan the application ID and the `.pem` file you downloaded.

Then choose your country and your bank. You go to the site of the bank to say yes, and come back. The permission lasts as long as the bank
decides, often a few months: Bragnan then says that it is over, and **Give the permission again** takes you back there.

The terms of Enable Banking allow your own personal accounts there, not those of a business nor of somebody else. This is why the key is
yours, and why an administrator cannot give one for everyone.

### A bank in the US or Canada

[SimpleFIN Bridge](https://bridge.simplefin.org) is a paid service, on an account of yours. Connect your banks there, make a **setup token**
for Bragnan, and paste it. The token works once. If Bragnan says that it was already used and you did not use it, delete it at SimpleFIN.

### A statement file

Save the lines of your account on the site of your bank, as **CSV**, **OFX** (also named QFX) or **CAMT.053**, and choose **Statement file**.
You see what Bragnan understood before anything is kept. Each bank writes CSV in its own way: when a date or an amount is wrong, say what each column
is.

A file does not change by itself. **Add a statement** gives the next one: lines that are already there are not added twice.

## Asking

Ask as you would ask somebody who has your statements in front of them. Bragnan adds up by itself, by month, by shop or by account, and never adds two
currencies together. It says how fresh the figures are when that matters.

**Lines**, at the bottom of the page, shows what your assistant can read. Accents and capitals do not count when you search there.

In a terminal:

| Command | What it does |
|---|---|
| `bragnan bank` | your banks, their accounts and their balances |
| `bragnan bank lines market --from 2026-05-01 --out` | the lines that match |
| `bragnan bank import statement.csv` | reads a file |
| `bragnan bank sync <bank>` | reads a bank again |
| `bragnan bank remove <bank>` | takes a bank out of Bragnan |

## When it no longer works

The card of the bank says why, and what to do. Bragnan reads each bank three times a day: many banks refuse more than four. After a failure it waits longer
each time, and it stops after eight in a row, until you press **Read again**. What it already read stays.

## What is kept, and where it goes

- Balances and lines, for you alone: nobody else on this instance sees them, not even an administrator in the app, nor the members of a
  shared space.
- The last four characters of an account number, never the whole number. The file of a statement is not kept.
- Your key of Enable Banking and the access of SimpleFIN, encrypted, never shown again.
- What your assistant reads to answer goes to the model that answers. With a model on your own server, it stays there. With an online
  model, it goes to the company that runs it. Choose the model accordingly.

**Remove** takes a bank out of Bragnan with its accounts and their lines, and ends the permission at the bank when there is one.
