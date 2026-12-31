# Fast mode

Bragnan takes the time a request needs: it searches, reads the pages, compares, and looks again when something is not clear. When you would rather
have a good answer in a few minutes than a complete one later, use **Fast mode**.

## Turn it on

- **For the next message**: open the **+** of the message box, then turn **Fast mode** on. `/fast` does the same from the keyboard.
- **While a request works**: the same switch, or `/fast`. Bragnan ends the step in progress, then answers with what it has already found. Nothing is lost.
- **After ten minutes of work**, Bragnan offers it by itself, under your question: **Answer in fast mode**. If you do nothing, it goes on.
- **In a terminal**: `bragnan ask --fast "…"`, `/fast` in `bragnan chat`, and `bragnan requests fast <id>` for a request at work.

To have it in every new request: [What every request starts with](usual-options.md).

The cross of its label gives the request its time back, as long as it has not answered.

## What changes

| | Ordinary request | Fast mode |
|---|---|---|
| Searches | as many as it needs | a few, made together |
| Pages it opens | as many as it needs | the two or three that decide |
| Helpers, [deep research](deep-research.md) | when the work is large | none |
| [Check before answering](answers.md#check-before-answering) | when you ask for it | none |
| After about three minutes | it goes on | it answers with what it has |
| At a limit of the instance | it waits for you | it answers with what it has |

The answer says what Bragnan did not check. What you ask it to do, such as writing an email or adding an event, is still done, and it still asks you
before it acts when it should.

## When to leave it off

Leave it off when a mistake costs you something: prices and times of a trip you are about to book, health, law, money, a comparison you will decide on. A fast
answer to such a question is a first idea, not a result.

Fast mode and a deep research, a goal, a check or deep thinking do not go together: the last one you choose stays.

## What a request works with

What you chose for a request is written above your question, for as long as you keep it: **Fast mode**, **Deep research**, **Goal**, **Urgent**, the check of the answer, and
how much it thinks. When Bragnan turned a deep research on by itself, the label says so, and gives its reason when you point at it or touch it.

## For administrators

**Administration → Features → Fast mode** takes it away for everybody. ([ADR-0286](../architecture/adr/0286-fast-mode.md))
