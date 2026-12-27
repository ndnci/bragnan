# ADR-0200: Comparing models on one message

- Status: Accepted (2026-12-26)
- Completes: ADR-0076 (choosing a model per message), ADR-0199 (versions of a conversation)
- Uses: ADR-0157 (features and their switches)

## Context

A person who may choose among twenty models has no way to know which one suits them, except by asking the same thing again and again, in a
conversation where each model reads the answer of the one before. Public rankings say little of their own questions, in their own language.

## Decision

**From a message that was answered, up to three other models answer it too.** Each gets what the first one had: the same words, the same files, and what
was said before. None sees the answer of another. The answers are written side by side, with the cost, the tokens and the time of each.

**Each answer is a version of the message** (ADR-0199). Until the person keeps one, it waits beside the conversation (`runs.compared`, without
`chosen_at`): no card, no search result, and nothing goes on from it. Keeping it is choosing that version. The others are deleted with their message, like
any version.

**An answer that is compared only reads.** The tools it is offered are those that look at something without asking the person. Three models that each
send the email would send it three times, and three that each save a memory would save it three times. It is told so, and writes what the
action would hold; the person asks for the action once they kept an answer.

**The models are those the person may choose already**, under the same settings of the instance and of the space. All are checked before the
first one is asked. Each answer is a request: it is paid, counted in the budgets, and takes one of the places of the requests at work. The person sees
that before they ask. The switch is `compare_models`, on by default: nothing is compared unless somebody asks.

## Not done

- No model judges the answers: the person does. A judge would add a cost, and an opinion that is not theirs.
- No score is kept from one comparison to the next: too few to mean anything.
- The assistant does not start a comparison by itself: it would spend several times the price of an answer without being asked.

## Consequences

- What lists the requests of a person leaves out those that wait: `board::ASKED` does it for all.
- A new tool that reads and asks nobody is offered to compared answers by itself (`Registry::only_reading`).
- A comparison shows how models answer, not how they act: one that is clumsy with tools can look good here. The guide says what the answers do not do.
