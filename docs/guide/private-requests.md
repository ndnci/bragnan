# Private requests

Ask something without leaving anything behind, like in a private window of a browser.

## Send one

Open the menu beside the send button and choose:

- **Send privately, with what Bragnan knows of you.** It answers as usual, with your memory, files and accounts,
  and writes nothing down.
- **Send privately, without anything about you.** The model is not told your name, your language or your time zone. It
  has no memory and none of your files, emails, calendar or saved passwords. It can still search the web, read pages, run programs
  and read the files you attach.

With an empty message, the choice waits for what you write next. The label above the message says that the
conversation is private, and what follows in it is private too. Leave it with the cross, or by starting a new request.

On the phone, the button **Private** is under the message. In a terminal:

```sh
bragnan ask --private "Which gift for Sam?"
bragnan ask --private=blank "Explain this symptom"
bragnan private               # those that are still there
bragnan private --delete-all
```

## When it is deleted

The conversation is deleted 24 hours after its last message, with every step and answer. An administrator can choose 1 hour, 7 days
or 30 days in **Administration**, AI models, **Private conversations**.

The bin beside the label deletes it at once. **Memory** lists the private conversations that are still there, to open or delete them.

## What stays

- **The provider of the model receives your messages**, as with any request. Only a [model on your own
  server](models.md) avoids that.
- What Bragnan makes or sends at your word: an email, a picture, a file. The files you attach are in Files.
- What the request cost, as an amount.
- A backup of the server made meanwhile, until it is removed.

## Private mode

The switch in **Memory** is for your whole account: nothing is remembered from any request until you turn it off, and
what you write meanwhile is deleted after a day. What Bragnan already knows of you is still used.
