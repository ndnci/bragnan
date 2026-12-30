# Goals

Some things take more than one answer: a comparison of ten products, a long document, a search that leads to another
one. Give Bragnan a goal, and it keeps at it by itself, turn after turn, without waiting for you to write "go on".

## Give a goal

- In the message box, choose **Goal** in the **+** menu, or begin with `/goal`, then write what you want. Your message is the goal, and
  this request its first turn; ten at most. If you see it only after an answer, an [advice](features.md#advice) may offer to **keep at it until it
  is done**.
- In a conversation, say how far to go: "keep going until the table has ten bikes, with a price for each". Bragnan asks you to
  agree, and the request you are in is the first turn.
- In **Tasks → Goals**, press **New goal**. Say what you want to reach, how it will be known that it is reached, and how many
  turns it may take: 10 unless you say otherwise, 50 at most.
- In a terminal, `/goal` in `bragnan chat`, `bragnan ask --goal MESSAGE`, or `bragnan goals add "Compare ten electric bikes" --when "the table is in my files" --turns 8`.

The second field matters most. "The table is in my files, with a price and a weight for each bike" can be checked;
"do it well" cannot.

## What happens

Each turn is a request like any other, in the same conversation: you see its steps, and you can write in between. When a turn
ends, a short check reads what was done and says one of three things:

- **Reached**: it stops, and you are told. Look at the result yourself: a check can be wrong.
- **Something is left**: the next turn begins, and knows what is missing.
- **You are needed**: only you can answer, or the last turn brought nothing new. It is put on hold and you are told why.

It is also put on hold when its turns are used up, when a turn fails, and when a turn could not be checked. Nothing goes on
until you say so. **Go on** gives it ten more turns when it had none left.

Under each answer that belongs to a goal, a line says which turn it was and where the goal stands, with **Pause**.
**Give up**, in **Tasks → Goals** or under the answer on the phone, also stops what is being done.

## What it costs, and what stops it

- Each turn costs like a request, and each check like a very small one. Both count in your budget. Once it is spent, the goal
  waits.
- Five goals can be under way at a time, one turn at a time, and 100 turns are made in 24 hours at most.
- What needs your agreement asks you in each turn, as always. What a page or an email said in one turn still counts as
  outside content in the ones after it, so that nothing is sent on its word.
- A goal, an automation or a task done alone cannot give Bragnan another goal.
- A private conversation has no goal: nothing of it is kept.

An administrator turns goals off for everyone in **Administration → Features**: none goes on, and those there were stay in
the list.

Something to do once, on a day of its own, is rather [a task left to Bragnan](tasks.md). Something that repeats is an
automation.

Why it works this way: [ADR-0193](../architecture/adr/0193-goals.md).
