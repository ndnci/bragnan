# ADR-0257: Instructions of a topic, and of a shared space

- Status: accepted
- Date: 2026-12-30
- Completes: ADR-0038 (one assistant, one name)
- Uses: ADR-0076 (choosing a model), ADR-0096 (roles), ADR-0097 (what asks first), ADR-0189 (live), ADR-0217 (health data),
  ADR-0221 (groups of spaces)

## Context

People asked for several bots: one that answers in English for work, one that never searches the web, one for the club. Several
assistants would split what Bragnan knows of a person, and each would need its own name, settings and permissions.

## Decision

- **There is still one assistant.** What changes from one subject to another belongs to the topic, which Bragnan already finds by
  itself: nobody picks a bot before writing.
- **A topic has instructions** (4,000 characters), files to refer to (10), tools it does without, and a model that answers. A
  **shared space** has the same without a model, written by its owners and administrators. They apply in the groups tied to it and
  to requests asked with that space open.
- **It only takes away.** A tool removed there is not offered, and cannot be found nor asked for during the request. Nothing there
  gives a tool, a right or an approval that the person does not have.
- **The instructions of a topic are its owner's words**, after those they gave for everything. What they ask in a message comes
  first. **Those of a space are not the words of the person who asks**: the model is told that they say how to answer, that they
  never ask for an action, and that the person comes first. What sensitive tools ask before acting does not change.
- **The model of a topic is one the person may choose.** One picked for a message wins over it. When it can no longer be used, their
  usual model answers and the screen of the topic says so. Health data follows the model that really answers.
- **The assistant can write the instructions of the current topic** when told how to work in it from now on. It asks every time,
  whatever the settings, with the text on screen: an instruction that stays must not come from a page it read. It never changes the
  model, the files or the tools, nor what a space follows.
- A topic merged into another takes its instructions there: both are kept when they fit together.

## Consequences

- The instructions go with each request of the topic, after the cached part: up to about 1,000 tokens each time.
- The topic is known once the request is filed, so a request filed elsewhere follows the instructions of that other topic.
- A request made for one thing (finding, arranging the screen, interpreting) follows none.

## Considered

- **Several assistants**: refused, for the reasons above.
- **A tool list that adds**: a space could then give its members' assistants what each of them refused.
