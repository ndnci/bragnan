# ADR-0297: The titles of the topics are looked at again at night

Status: Accepted · Date: 2027-01-01 · Completes [ADR-0116](0116-topics-by-themselves.md), [ADR-0191](0191-memory-tidied-every-week.md)

## Context
A topic is named from the request that opens it. What follows often says better what it is about, and nothing looked at the title again. A person found the requests of one of their automations under the title
of something its program had read on the first day, and thought that they were filed in the wrong place.

## Decision
- **At night, before the memory is tidied, one short reading looks at the titles** of the topics used since the last look: 20 at most, each with the first words of its six latest requests. It is asked of the
  light model when there is one. Without a topic to look at, nothing is asked.
- **Only a title that misleads is changed**, not one that could be better: a title people know is worth more than an elegant one. A corrected title is left alone for 30 days.
- **What somebody chose is never touched**: a title the person wrote, or had the assistant write, and the topic of an automation, which has the name of the automation.
- **The person is told**, with the old title and the new one, in the inbox. They rename the topic if they prefer another.
- **It belongs to the tidying of the memory**: the same switch for the instance, the same choice for each person (when, or never), the same limit for a day.
- What the model read and answered is erased once used.

Measured on 2027-01-01 with DeepSeek V4.1 Flash, on invented topics: one look at 20 topics costs about 0.001 $ at the public price and takes 14 to 20 seconds. Three looks out of three corrected the three titles that
misled, and left the other 17 alone.

## Considered
- **Moving requests to another topic by itself**: a wrong move hides a conversation, and the person already has a button for it in each request. Not done.
- **Naming again after each request**: many more requests to a model, and titles that change while one looks at them.
- **A setting of its own**: one more choice for something nobody would look for.
