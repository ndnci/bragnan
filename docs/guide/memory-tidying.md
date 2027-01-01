# Tidying the memory

The longer Bragnan knows you, the more it remembers twice: the same thing in other words, an address that changed, a trip
that is over. At night, it looks over your memory and proposes what to do about it. You find it at the top of
**Memory**, and a notification says when something waits for you.

## What it finds

| | What it proposes | What you can do |
|---|---|---|
| Memories that say the same | One text for all of them | **Put together**, after changing the text if you like, or **Leave them apart** |
| Two memories that cannot both be true | Nothing by itself | Choose which one is right, under **To review** |
| Something that is over: its date passed more than 30 days ago | To forget it | **Forget it** or **Keep it** |
| A guess that Bragnan noted once and that never served for 90 days | To forget it | **Forget it** or **Keep it** |

What you refuse is not proposed again for six months. At most 20 proposals wait at the same time.

**Look now**, at the top of the card, does it at once. In a terminal: `bragnan memory tidy now`, then `bragnan memory tidy`
to read what was found, `tidy yes <id>`, `tidy no <id>` and `tidy undo <id>`. You can also ask Bragnan where it is.

## The titles of your topics

Bragnan names a topic from its first request, when nobody knows yet what it will be about. The same night, it reads the titles of the
topics you used lately, with the first words of their requests, and gives a better one to a topic whose title misleads. A
notification gives you the old title and the new one.

A title that you chose is never changed, nor one that you asked Bragnan for. A title it corrected is left alone for 30 days. The topic of an
[automation](../operations/automations.md) has the name of the automation.

## Let it do more, or less

In **My Bragnan → Assistant → Tidying your memory**:

- **Ask me** (the choice at the start): nothing changes before your answer.
- **Put them together**: memories that say the same become one at once, and you are told how many. What comes from a
  document or from another assistant still waits for your answer.
- **Never look**.

**How often** says when: every night, once a week or once a month.

Whatever you choose, nothing is forgotten without you.

## Take apart

What was put together can be taken apart for 30 days, on the same card: each memory is back as it was. The memories from
before stay behind the one that took their place, in its history. If you make Bragnan forget that one, it forgets them all.

## What it costs, and what is read

Finding memories that look alike costs nothing: it is done on your server. When there are some, one short request goes to
your model with up to 12 groups of 5 memories, and counts in your spending limits. Memories already compared are not sent
again. Nothing is compared with fewer than 10 memories. The titles of the topics are one more short request, for 20 topics at most, and none
when no topic was used. Nothing is looked at while Bragnan remembers nothing for you.

The most it may spend in a day is shared with [the reading of your day](memory-at-night.md).

An administrator turns it off for everyone in **Administration → Features → Tidying the memory**, or with
`BRAGNAN_FEATURE_MEMORY_TIDY=off`.
