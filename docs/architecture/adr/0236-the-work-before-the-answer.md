# ADR-0236: The work before the answer, shown as it is done

- Status: Accepted (2026-12-28)
- Amends: ADR-0005 (run events), ADR-0092 (the card of an answer)
- Uses: ADR-0170 (how much a model thinks), ADR-0084 (languages)

## Context

A request that works for two minutes showed the steps it goes through, and nothing in words. What the model wrote before its actions ("I look
at the three offers first") was put in the card of the answer, which then stayed still until the end, as if the answer were stuck. Other
assistants show what the model thinks and does as it comes, then fold it away.

ADR-0005 said that the reasoning of a model is never requested nor stored. It dates from when no provider gave a text meant to be read. They now
do: a summary (Anthropic, OpenAI) or the reasoning itself (DeepSeek, Gemini, most models behind OpenRouter, Vercel AI Gateway or Ollama).

## Decision

**One list, in the order things happened**: what the model thinks, what it says before its actions, and the actions with what came out of them.
It is above the answer, under the time the request has worked. It is open while the request works and folded once it is over, under "Worked for
2 minutes"; a click opens it. What the person opened or closed stays so until the request ends. The time counts the work only: not what the
request waited for the person, nor its turn.

**What is said before an action is not the answer.** It is written in the card as it comes, since nobody knows yet that an action follows. As soon as
one does, a `run.aloud` event of kind `said` takes it out of the answer and puts it in the list. The answer is the last message alone. The model is
asked to say in one short sentence what it does and why before it uses tools.

**What the model thinks is shown when its provider gives it.** It comes in pieces, `thought.delta`, for those who watch, and is kept whole once, as a
`run.aloud` event of kind `thought`, 6000 characters at most. Providers that give it only when asked are asked; one that refuses is asked again
without, once, and no more in that request. Nothing is asked for that costs more: the model thinks as much, and is billed the same.

**It is outside content like the rest.** A page the model read can speak through what it thinks: it is shown as words alone, without links nor
pictures, never read aloud, never sent back to the model as an instruction, and never part of what is shared or copied.

**An administrator can turn off what the model thinks** (`thoughts`, on by default). What it says and does stays.

## Consequences

- What a model thinks is not always what it does, nor right. It is quieter than the rest, and three lines of it are shown until it is opened.
- It may be in another language than the person's: models think in the language they like. It is not translated.
- It goes with the request: deleting the request or its conversation deletes it, and a private request keeps it no longer than the rest.
- A masked name (ADR-0197) is put back in a thought as in an answer, for the person only.
- The phone app has the same list; the terminal writes it in grey as it comes; editors get thoughts by their own protocol.

## Rejected

- *Only a sentence that says what it does now.* It exists beside the sphere, and tells neither why nor what came before.
- *A second model that sums up each step.* It costs, it is late, and it may say something else than what was done.
- *Keeping nothing of the thoughts once over.* People open the list to understand an answer that surprises them, which is after it.
- *Showing the raw commands and results.* They are in the details of the request, for those who want them.
