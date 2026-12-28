# Notes and comments

A Markdown file in **Files** is a note. Notes can name each other, and people can write comments beside any file.

## Link your notes

Write the name of a file between double brackets:

```md
We leave on Friday. See [[Trip to Porto]] and [[Budget|what it costs]].
```

- While you write, after `[[`, Bragnan offers the names of your files. The arrows choose, Enter writes the name, Escape leaves it as it is.
- `[[Name|other words]]` shows other words. `[[Name#Heading]]` works too, and opens the file at its start.
- The case does not matter, and `.md` is not needed. The name of a file that is not a note works as well, with its ending: `[[Tickets.pdf]]`.
- The file must be in the same space. When two have the same name, the one in the same folder comes first.

Press a link to open the file. When no file has that name yet, Bragnan offers to create it.

Under each note, **Linked notes** shows the notes that name it, and those it names. If you give a file a new name, the links to it still work, until
another file takes the old name.

Notes that you bring from another app with links of this form work as they are. Those written before this version are read by themselves, a few minutes
after the update.

## Comment a file

Under any file, picture or PDF included, write in **Your comment**. To comment some words only, select them in the preview of a note or of a text, then
press **Comment these words**. The file itself does not change.

- Everyone who sees the file sees its comments. Those who may change it can write some, answer, and mark a discussion as settled.
- Whoever added the file is told of a new comment, and so are those who wrote in the same discussion. Choose how in **My Bragnan → Notifications**.
- Settled discussions leave the list. A button shows them again, and any of them can be opened again.
- You can change or delete only what you wrote. Deleting a comment deletes the answers under it.

A link that you share shows the file alone, without its comments.

## Write together

In a shared space, open a text file with **Edit** while somebody else has it open: you write in it together. Each of you sees what the others type,
as they type it, and where their cursors are.

- Undoing takes back your own words, never those of the others.
- When one of you presses **Save**, the file has a new version, for everyone.
- What nobody saved is not lost: it is there for whoever opens the file later, for 30 days after the last change. **Undo it for everyone** goes back
  to the last version.
- When your connection is lost, go on writing and keep the page open: what you type leaves as soon as the connection is back.
- If the file is saved from elsewhere meanwhile (your assistant, a phone, an upload), everyone sees the new version when nothing waits to be saved. When
  something does, Bragnan asks which one to keep.

It is for text files up to 256 KB, in the web app. On the phone and in a terminal, you edit alone, and nothing is ever saved over a newer
version.

## With your assistant

Ask it, for example:

- “What did I write around the trip to Porto?”: it follows the links from one note to the others.
- “What do the comments on the budget ask for? Change the file accordingly.”
- “Answer Bob's comment that Thursday suits me.”: it shows you the comment before it writes it. The comment then says that it came from your assistant.

## On the phone and in a terminal

In the phone app, the speech bubble beside a file opens its links and its comments.

```sh
bragnan files linked "Trip to Porto"
bragnan files comments "Trip to Porto"
bragnan files comment "Trip to Porto" "Thursday is cheaper" --about "Friday"
bragnan files settle <id of the comment>
```

## Turn it off

An administrator can turn it off in **Administration → Features → Linked notes and comments**. Double brackets are then only text, and no comment is shown.
The comments stay, and come back when it is turned on again.

**Writing together** has a switch of its own there. Without it, each person edits alone, as in your own space.
