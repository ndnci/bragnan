# Hiding personal data from models

<!-- cspell:ignore Lilas -->

To answer you, Bragnan sends your conversation to the service of your model. It can first replace what is personal in it. The real values
are back in the answer before you read it, and in what Bragnan does for you. Design:
[ADR-0197](../architecture/adr/0197-personal-data-hidden.md).

| In your conversation | What the model receives |
|---|---|
| An email address | `person001@masked.invalid` |
| A phone number | `+999000000001` |
| A bank account (IBAN) | `IBAN-001` |
| The number of a payment card | `CARD-001` |
| Your first and last name, and the words you list | `Masked-001` |

The same value has the same stand-in in the whole conversation: the model still knows who is who.

## Turning it on

It is off by default.

- **For you, with every service**: **My Bragnan → Models → Your personal data**, or `bragnan settings set hide-personal true` in a
  [terminal](../guide/terminal.md). Models that run on your own network still receive everything.
- **For one service**: the **Hide personal data** switch on its card. On a shared service, an administrator sets it for everyone.

Add to the list the names that matter to you: a relative, a street, a company. In a terminal:
`bragnan settings set hidden-words "rue des Lilas,Lovelace"`.

## What it does not hide

- **Pictures, recordings and voice**, and what you ask a service to draw or to say.
- **Memory search**, when it uses a service: the documents it reads leave as they are. Choose a model of this server in **Administration →
  Memory search** to keep them here.
- **Names that are not in your list**, and addresses or numbers written in an unusual way.
- **What Bragnan sends for you**: an email goes to its real address, a search holds the real words.

A model that sees stand-ins cannot use what they hide, such as the country of a phone number. For full privacy, use
[models on your own server](../guide/models.md).
