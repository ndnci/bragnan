# Reading your day again

During a conversation, Bragnan notes what is worth remembering of you. It misses some: you ask for a doctor, and say on the way that
you moved. At night, it reads again what you wrote to it during the day, and remembers what it had missed. A notification says
how many things it found.

## What you see

At the top of **Memory**, the card **Found in your conversations** has each find, with your own words and the day you wrote them.

- What was remembered can be **taken back** for 30 days. Bragnan does not learn it again, and if it had taken the place of another
  memory, that one comes back.
- What **waits for you** is remembered only when you say so. You can change the words first. What is most private, such as your
  health, always waits.

**Read now** does it at once. In a terminal: `bragnan memory found now`, then `bragnan memory found` to read the list,
`found yes <id>`, `found no <id>` and `found undo <id>`.

## What is read, and what is not

Only what you wrote yourself. Private conversations are never read, nor what was imported, or written by an automation or another
program. What you paste from somebody else is not taken for something you say. A password or a key is never kept.

Nothing from before the feature is read, and nothing older than 7 days.

## Let it do more, or less

In **My Bragnan → Assistant → Reading your day again**:

- **Remember it** (the choice at the start): it joins your memories, and you are told.
- **Ask me**: you answer for each find.
- **Never read again**: only what is noted during a conversation is remembered.

## What it costs

One short request, or four after a long day, to the light model of your choice when you have one, else to your main model. It is
counted in your spending limits, and has one of its own: **The most it spends in a day**, shared with
[tidying your memory](memory-tidying.md). An administrator sets the most for everyone (0.20 a day at the start), and you can choose
less. A model without a known price, such as one that runs on your own server, counts for nothing.

An administrator turns it off for everyone in **Administration → Features → Reading the day again**, or with
`BRAGNAN_FEATURE_MEMORY_REREAD=off`.
