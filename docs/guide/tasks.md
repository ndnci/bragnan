# Tasks left to Bragnan

Any task can be left to your assistant. It does it by itself, while you do something else, and tells you when you
can read the result. You mark the task done yourself, once you have read it.

## Leave a task

Open a task, turn on **Leave it to Bragnan**, and choose when it begins:

- **As soon as possible**: within a few minutes, when nothing else is being done for you.
- **On the day it is due**: at its time, or at 8 in the morning, in your time zone, when it has none. A task that
  repeats comes back with the next one left to Bragnan as well, when you are the one who marks it done.

Write in the notes what is needed to do it well: Bragnan reads the title, the notes, the subtasks still to do and the
links. You can also ask for it ("take the task about the plumber", "do this one every Monday"): Bragnan asks you to agree
first. In a terminal, `bragnan tasks leave <task>`, with `--on-its-day` to wait for its day.

## While it works

The top of the task says where Bragnan stands: it will do it, it is on it, it needs your answer, there is something to
read. **Stop** ends it at any time.

- One task is done at a time for each person, the most urgent first, once the tasks it waits for are done.
- It is a request like any other, in a topic of its own, linked from the task: open it to follow its steps, or to go on
  talking about it.
- What needs your agreement asks you, as always. Nothing is sent, bought or deleted because you were away.
- The result arrives in your inbox, and on your phone and in your chats when they are connected.
- **Mark as done** closes the task. **Do it again** begins it once more.

## What it never does

- It never marks the task done.
- It begins 20 tasks in 24 hours at most, and none once your budget is spent: it waits until there is some again.
- It never begins again by itself what it had begun: it may already have acted. A task that did not finish says so, and you
  press **Try again**.
- It does not begin a task that somebody else changed after you left it, in a shared space: it stops, and you read it again.
- An automation, or a task being done, cannot leave it another one.

## Turn it off

**My Bragnan → Assistant → Tasks left to Bragnan** turns it off for you: a task you leave to Bragnan is then only marked, and
**Ask it now** prepares the request. An administrator turns it off for everyone in **Administration → Features**.

Why it works this way: [ADR-0163](../architecture/adr/0163-tasks-done-alone.md).
