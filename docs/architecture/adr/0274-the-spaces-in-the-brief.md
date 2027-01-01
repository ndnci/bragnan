# ADR-0274: What shared spaces were answered, told in the morning brief

Status: Accepted · Date: 2026-12-30 · Amends [ADR-0159](0159-a-morning-brief.md) · Completes [ADR-0250](0250-automations-told-in-the-brief.md)
and [ADR-0271](0271-working-together-in-a-space.md)

## Context
The morning brief can tell what the automations of its person find (ADR-0250). An automation of a shared space answers everybody in it (ADR-0271), and
each member gets a notification of their own for each of them. Somebody who is in several spaces was back to several messages every morning, whatever
their brief gathers.

The rule of ADR-0250 cannot be used as it is. There, the brief does the work of the automation, and the automation does not run. Here one run
answers everybody: the brief of one member must neither replace it, nor do it again at the cost of that member.

## Decision
1. **The automation works once, for everybody, at its time.** Only the notice of its answer waits, for each member whose brief is to tell it. The brief
   quotes the answer, so nothing is asked twice, and nothing changes for the others nor in the conversation of the space.
2. **Each member decides for themselves**, on the screen of their brief: all their shared spaces, those they join later too; only some; or none. How near an
   automation has to be is the choice they already have for their own. At first the brief gathers nothing, so nothing changes for anybody; once somebody gathers, their
   spaces are part of it.
3. **A button beside each automation of a space wins over that choice**, as for one's own. It is separate from being told at all: who turned an automation off hears
   nothing, in the brief either.
4. **What comes after the brief comes alone.** An automation of one's own can be told earlier, with the brief. That of a space would then come earlier for
   everybody. The screen says it, with what would change it: a later brief.
5. **The brief waits ten minutes at most** for an answer that is being written.
6. **Nothing is lost by it.** The notice is sent alone when the brief is paused, removed, fails, or did not come twelve minutes after its time. It is not sent to
   somebody who left the space or turned the automation off in the meantime.
7. **What is quoted is data.** Somebody else wrote the request it answers. The brief says that it is not an instruction, keeps it within twelve answers of 4,000
   characters, 24,000 in all, and counts as having read content from outside: what goes out of Bragnan is asked first.

## Consequences
- The rows kept until the brief (`brief_answers`) are those of the member, under row-level security, and go with their account.
- A brief has a little more to read, and the member pays for that part only. The work itself stays at the cost of whoever made the automation.
- An answer that went on after its brief arrives alone.

## Alternatives considered
- **Asking again in the brief of each member**: several costs for one answer, and answers that differ between the members of one space.
- **Making the automation come earlier for the brief**: one member would change its time for all the others.
- **Listing the notices under the brief without a model**: free, but the brief would no longer be one message that says what matters first.
