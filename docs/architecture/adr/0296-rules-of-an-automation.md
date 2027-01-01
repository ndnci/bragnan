# ADR-0296: An automation keeps how its work is done

Status: Accepted · Date: 2027-01-01 · Completes [ADR-0066](0066-automation-programs.md), [ADR-0187](0187-ask-for-a-change-of-an-automation.md)

## Context
The program of an automation wakes the assistant with a request that was approved with its version. Each wake is a request of its own, which has read none of the conversations before. A person had explained in
one of them how a picture was to be made, with a script that was there; the assistant did it that day and noted a memory about the picture, without the script. Two days later another wake made no picture,
and a third one wanted to use an image model. What a person decides about a work that comes back was nowhere the work could read it.

## Decision
- **An automation that runs a program has rules**: the person's own words, up to 4,000 characters, told at each wake after what the program asks and before what it found. They come first when both differ. What
  was put off ([ADR-0282](0282-automations-finish-later.md)) follows them too.
- **They are no part of the program**: changing them makes no new version to approve, since they give it no site, no service and no right. An automation without a program has its request for that.
- **The assistant writes them when the person says how the work must be done**, with `change_automation`, which shows what they were and what they become, and waits for their approval. The tool that
  remembers says so too. A wake never changes them: only a request of the person does.
- **The person reads and changes them** on the page of the automation (**Your instructions**), or with `bragnan automations rules` in a terminal. A text that looks like a secret is refused, as anywhere a model reads.

## Considered
- **Leaving it to the memory**: it is found by likeness, among everything else, and a run that does not ask does not know.
- **A new version of the program for each change of words**: an approval of code for a sentence, which people would stop reading.
- **Giving each run what the one before did**: it repeats a mistake as well as a good answer.
