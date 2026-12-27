# ADR-0195: A second opinion before an action nobody is asked about

- Status: Accepted (2026-12-26)
- Uses: ADR-0009 (policy of tools), ADR-0095 (short readings without tools), ADR-0157 (a switch for each feature)
- Completes: ADR-0039 (outside content), ADR-0097 (how free the assistant is), ADR-0117 (answers that hold for longer)

## Context

Where the assistant acts freely (ADR-0097), an email leaves without a question. Where it is careful, a tool that the person
allowed for good does the same. The rules decide on the tool and on what the request read; none looks at whether **this**
email is what the person asked for. The model that wrote it is a poor judge: it is in the middle of the conversation, and what
misled it is still in front of it.

## Decision

### One look, apart from the conversation

Just before such an action runs, a short request to the model of the run compares it with what the person asked. It has no tool and
no history. It gets, as data: the person's message, whether the request read outside content, and the action with its
arguments, without secrets. It answers `fine`, or `ask` with one sentence in the person's language.

### It can only tighten

It is asked about what the rules let run, never about what they refuse or already ask. `fine` lets the action run as it would have.
Anything else asks the person: `ask`, an answer that cannot be read, no answer in 20 seconds, a spending limit. The approval has the
reason `second_opinion`, and the sentence is on the card. The answer counts for this action alone: the next one may be another
matter. A helper cannot ask, so the action goes back to the main agent, as for ADR-0039.

A person's answer is not questioned: a call they already answered is not looked at again.

### Which actions

Those that the careful rules ask about: sensitive or critical, whatever makes them run now. Reading, searching and what stays on the
instance are not looked at. An action whose own card asks the person (ADR-0140) is not either.

### Who chooses

The feature `second_opinion` is on by default, and an administrator turns it off for everyone. Each person chooses where: where the
assistant acts freely (the default), for every weighty action, or never. The choice is in Permissions and in the terminal. It never
changes from a conversation, since what the assistant reads could ask for it.

## Consequences

- A weighty action costs one more short request, and comes a few seconds later. It counts in the budget of the request.
- The same model judges, so what it does not understand stays not understood. It is spared the conversation and the text that may
  have misled it, which is where most of the gain is expected. This was not measured on a set of attacks.
- An automation that runs at night can wait for its owner because of a doubt. That is the purpose; "never" is there for who prefers
  otherwise.
- The offline model agrees unless the request holds `[[doubt]]`, for the tests and the demo.
