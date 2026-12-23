# ADR-0082: A request is shown by its steps, not as a chat card

Status: Accepted · Date: 2026-12-19 · Replaces the checklist of
[ADR-0009](0009-tools-policy-and-agent-loop.md) ·
Amended by [ADR-0092](0092-answer-card.md): the answer is a card, and takes the steps in once done

## Context
A request opened a card under the sphere: the question, a checklist, a list of tool calls with
technical sentences, notices, then the answer. It read like any chatbot, put what matters (where it
is, what it needs, the answer) among details few people want, and an approval was one more box in a
scrolling list. The sphere, which already speaks when a model is missing or an action waits, said
nothing of the request itself.

## Decision
- **Steps.** Above the answer, big icons on one line: understanding, what the agent does, the
  answer. `apps/web/src/lib/runSteps.ts` computes them from the run's events alone, as a pure
  function. With a plan (`update_plan`), they are the plan's steps, added and changed as it changes.
  Without one, the actions that follow each other on a subject are one step. Keeping the plan and
  looking for tools are not steps.
- **Five at most are in sight** (six until 0.9.0), never wider than the composer, fewer on a narrow screen. The others
  are in a row that scrolls, with previous, next, first and last buttons that stop at the ends. It
  follows the current step, except for eight seconds after somebody moved it.
- **The sphere speaks for the request**: one short sentence on what it is doing, and what it needs.
  An approval, a pause, a browser to take over and a failure have their buttons there; the step it
  waits at takes the warning colour and breathes (still when motion is reduced). Beside the sphere
  on a wide screen, in the page on a narrow one, where it covers nothing.
- **On a phone, from the first words of the answer, the answer has the screen**: the sphere is a small one in the top
  corner, across from the buttons, and says what it does in one line beside it. Only what needs more (why it failed, a
  question, buttons) is in the page. The head of the answer stays in sight while it is read. The same in the phone app.
- **The answer is in the page**, without a box.
- **See everything**, in the bar of the answer (ADR-0092), and each step open the details of this one request at `/requests/<id>/details`: the part of
  Activity about a run, with the question, its files, the topic, the memories used, the model and
  the cost, and each action under the map. The timeline lists them already, so there the list goes.
- **The agent dresses its plan**: `update_plan` takes for each step a short title in the person's
  language, a few words on what it is for and an icon from a fixed list. An icon it makes up is
  dropped, never an error: a plan must not fail for its looks.

## Consequences
- What is said on screen is in the person's language; the sentences tools write for the model, in
  English, are in the details only.
- Small models that never plan still get steps, from their actions.
- A plan whose last steps were never ticked shows them as not done: the app does not claim more
  than the agent said, except for the step under way when the answer came.
