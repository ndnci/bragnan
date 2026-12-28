# ADR-0230: Advice under an answer

- Status: Accepted (2026-12-27), completed on 2026-12-28 (what is asked again and again)
- Amends: ADR-0170 (how much a request thinks), ADR-0172 (a request that cannot wait)
- Uses: ADR-0093 (views of an answer), ADR-0157 (features and their switches), ADR-0200 (comparing models)

## Context

Bragnan can think longer, ask other models, do a deep research, and let a request go before the others. Each has its place in a menu, and
each helps only the person who knows that it exists and when to choose it. Most people do not, and should not have to.

ADR-0170 and ADR-0172 left these choices to the person alone: a deeper thought costs more, and an assistant that decides what is urgent would find
everything urgent. Both reasons still hold. What was missing is somebody who says: "here, this would help".

## Decision

**Bragnan proposes, the person presses.** Nothing is started, stopped or paid before that.

**Under an answer, at most one advice**, a view that the model writes at the end of it (`advice`: the way, and why in one sentence):

- *think longer*, when the question is hard and part of the answer is unsure, or when the person doubts it;
- *ask other models*, when they are still not satisfied after that;
- *start a deep research*, when it takes many sources, and only where the assistant may not start one by itself.

The model that answers is the one that knows what it was unsure of: no other call to a model is made, before or after. Its instructions name only the
ways that are open to this person now, for this request; when none is, they say nothing of it.

**The server decides what is shown, not the model.** In a trial, the model wrote an advice that its instructions had not named: it knows the view
from the list of all of them. An advice whose way was not open is taken out of the answer before it is kept (`Ways::only`), so that somebody who
turned advice off never sees one.

**Pressing sends a new message in the same conversation**, with deep thinking or as a deep research. The same request is never made again:
an email it sent would be sent twice. Asking other models opens the window of ADR-0200, where the person chooses them.

**Under a message, "this can go first".** When its words say that it cannot wait and other requests of the person work, a note offers to let it
go first. The words are a short list in each language (`advice::pressing`), looked for in what the person typed: not in a file, a page or an
answer, so nothing that is read can call itself urgent. No model is asked.

**What is asked again and again could come by itself** (2026-12-28, the way `automate`). People ask for the same weather, the same rate or
the same summary each day, without knowing of automations. The server counts, without a model: messages of the last 60 days that share at
least half of their words (without the empty ones, the endings, the numbers and the dates), sent on three different days or more. Only then do
the instructions name this way, and the model judges whether a new answer each day or week would serve the person: "go on" is also said every day.
- It is proposed once for the same thing, whatever they made of it, and not when an automation of theirs is about it already.
- Pasted texts, private conversations, automations and helpers do not count. Nothing new is kept: the messages are there.
- The button asks for it in a new message. The automation is made with `create_automation`, which shows its next runs and asks as always. The
  advice is followed when an automation is made in that conversation, not when the button is pressed.

**It stops when it is not wanted.** Each advice is kept on its request with whether it was followed (`runs.advice`, `runs.advice_taken`).
After five in a row left alone, nothing is proposed for thirty days. Each one can be closed, and the person turns all of them off in My Bragnan,
Assistant. An administrator does it for everyone with the feature `advice`, which is on at first.

**Only where it can be taken**: requests that the person typed in the app, on the phone or in the terminal. Not in automations, for helpers, nor in
private conversations without anything about the person.

## Considered

- **A small model that reads each message first** and chooses the mode: time and money on every request, to be wrong about some.
- **Choosing without asking**: a person who did not ask for it would wait longer and pay more.
- **Rules on the message** (its length, its words) to propose deeper thinking: a long message is often simple, and a short one hard.
- **Proposing before the answer**: most answers are good. After it, there is something to judge.

## Consequences

- A new way to help is a value of `way` in `contracts/answer-views.json`, a line in `Ways::guide` and its texts.
- The advice is as good as the judgement of the model: a small one proposes less well. The limits above keep it from becoming a nuisance.
- Measured on 2026-12-27 with a small model (DeepSeek V4.1 Flash) on 20 short conversations, 6 where an advice helps and 14 where it does not
  (`node scripts/live-check.mjs advice`): 20, 20 and 19 of 20 right, and none in the 14. With a first wording that did not say "even when you are sure",
  two people in doubt got nothing (18 of 20). A deep research is not in this measure: the same script refuses the pages it would read.
- Where the button is not known (a connected chat app, a copy of the answer), the sentence is written as text.
