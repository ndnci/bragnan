# Files

Everything you send to Bragnan and everything it makes is in **Files**, in folders, with its earlier versions and a trash.

## Files put away by themselves

In your own space, two folders fill by themselves:

- **Made by Bragnan**: the documents, pictures and other files it makes for you.
- **Sent in conversations**: what you attach to your messages.

They are made the first time they are needed, in your language. You can rename them or move them: Bragnan still finds them. What you
put in Files yourself stays where you put it, and nothing is put away in the spaces you share.

Something more precise always comes first:

1. **your sorting rules** (Files → Sorting): by name, type or origin;
2. **the folders you choose**: when you move the files Bragnan makes to the same folder more than once, it puts the next ones there.

To turn it off, or to put away the files that were there before: **Files → Sorting**. It is also in **My Bragnan → Assistant**, you
can ask Bragnan, or, in a terminal, `bragnan settings set sort-files false`.

## Deleting a file

A file you delete goes to the trash, where you can restore it. A conversation where it is still shows it. Bragnan can put files and folders in
the trash when you ask; only you empty it.

When you delete it for good, or empty the trash, Bragnan first says where it is used: in how many of your conversations, rows of your
tables, and robots. **See where** lists them, and a click opens the one you choose without deleting anything. Afterwards, the
conversation keeps the file's name in its place, with a badge that says the day you deleted it. That goes when you delete the request.

Why it works this way: [ADR-0228](../architecture/adr/0228-files-kept-tidy.md).
