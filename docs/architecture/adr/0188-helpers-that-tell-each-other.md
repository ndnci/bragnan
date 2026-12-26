# ADR-0188: The helpers of a request know the parts of the others and tell each other what they find

- Status: accepted
- Date: 2026-12-26
- Amends: ADR-0123 (what a helper is given to read), ADR-0173 (helpers had none of its tools)

## Context

The helpers of a request work side by side and knew nothing of each other. Two of them could read the same page, and what one found
that changes the work of another was only read by the main agent, once all of them had ended.

## Decision

- **Each one knows the parts of the others**: their titles, under its own task, with the words "leave them to it". The titles are those of
  the main agent, which wrote its task too.
- **One tool, `tell_helpers`**, for helpers only and when there are several: a finding of one or two sentences, for all the others. It has no
  addressee: the one that writes does not know who needs it.
- **A finding is information.** It orders nothing and allows nothing. It stays in the request, whose helpers already share what counts as
  read outside (ADR-0039): it washes nothing and adds nothing.
- **It is read, not delivered.** A finding is kept with the request, and each helper takes what it has not read before its next step. One that
  waited for its turn reads what was found before it started, and nothing has to know who is at work.
- **Few and short**: a helper tells 3 findings of 500 characters at most, and reads 10 at most, since each word is read again at every one
  of its steps.
- **Seen**: a finding is a step of the helper that tells it, and of each one that reads it.
- **The same two switches as ADR-0173.** Off, a helper still knows the parts of the others, which costs a line.

## Consequences

- The tool does not reach the other requests of the person: a request speaks for its helpers.
- A finding made while the others write their answer is read by nobody but the main agent, in the answer of the one that made it.
- What it saves depends on the work: with parts that have nothing in common, nothing. Nothing is claimed before it is measured.

## Considered

- **The tools of ADR-0173 for helpers**: waiting for one another would hold their places, and handing work over goes against the limits of the
  request.
- **A board that each one reads when it wants**: one more call at each step to find it empty.
- **Giving each one the results of those that ended**: whole answers, most of them of no use to the others.
