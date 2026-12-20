# ADR-0085: Requests that hold on: new attempts, another provider, and a way out of circles

Status: Accepted · Date: 2026-12-20

## Context
A model call fails for reasons that pass (too many requests, an overloaded or unreachable provider)
and for reasons that do not (a refused key, an unknown model). Bragnan treated them alike: one
failure moved the request to the next model of the profile, and with a single model the request
failed, when the same call a few seconds later would have answered. A model chosen for a message
had nothing behind it at all (ADR-0076).

The loop guard (ADR-0009) counted identical calls: three stopped the request with a summary. That
ended requests that only needed to be told that they were repeating themselves, and missed others
(asking the same thing in other words, and getting the same answer each time).

## Decision

### The same call again
- A call that failed **before producing output** for a passing reason (`408`, `429`, `5xx`,
  a time-out, a network error) is made again up to `model_retries` times: **5** by default, 0 to 10.
- The wait starts at 1 second, doubles, stops growing at 30, and is spread at random over its upper
  half so that requests refused together do not come back together. A provider that says how long to
  wait (`Retry-After`, `retry-after-ms`) is obeyed up to 30 seconds; asking for more is an answer:
  the next model takes over.
- A call that hung for more than a minute before failing is not made again.
- Stopping the request ends the wait at once.
- Each new attempt is a `model.retry` event (model, provider, attempt, attempts, wait), shown by the
  sphere.

### Another model
- The models of the person's order come first, as before. With `model_failover` (**on** by default),
  the request then goes on with the models of the profile when the person had chosen one for the
  message, then with the default models of the other providers they can use, four at most. Each
  switch is the `model.fallback` event of ADR-0010, seen by the person.
- **The local and private profile never leaves the person's infrastructure**: only local providers
  take over, whatever the setting.
- A model that failed after every attempt is left alone for a minute (ten at most when its provider
  asked for it) by the requests that have another one. This is kept in the memory of the process: it
  spares calls, it decides nothing.

### Round in circles
Repeating is judged by what comes out of it, not only by what is asked. In order:
1. The second time an action gives the same thing, the model is told so in its result.
2. The third time, the action is not made: the model gets the result it already has.
3. The fourth time, five actions alike whose results differ, or five readings in a row with the same
   answer, are a circle. A reading made again after something changed is not.
4. The request gets **one fresh start**, and up to six more turns: repeated results are replaced in
   what the model reads, and it is asked to say why it was stuck and to take another way. It goes on
   with the performance models when there are some, unless the model was chosen by the person or the
   profile is local and private (`performance_reason = stuck`).
5. Still stuck, it asks: what it found, one question, and two or three answers to choose from.
Three failed actions in a row lead to step 4 the same way.

### Going on
- A request that stopped before its end emits `run.choices` (why, and the answers to choose from, or
  none). The screen shows them as buttons, or **Continue**. Either is the next message of the same
  conversation, which holds what was found: nothing starts from zero.
- The question and its answers are also in the message itself, as a numbered list, for chat apps and
  other clients that have no buttons.
- A request that failed offers **Try again**, which sends the same words and files, and **Choose another
  model** when the model is what failed and choosing is allowed.

### Where it is set
Administration → Shared models, two settings of the instance (ADR-0083): `model_retries`
(`BRAGNAN_MODEL_RETRIES`) and `model_failover` (`BRAGNAN_MODEL_FAILOVER`).

## Consequences
- A busy provider costs seconds instead of the request. At worst, five attempts take about half a
  minute before another model takes over.
- A model chosen for a message can be replaced when it fails. The window where it is chosen says so,
  and so does the switch. An administrator who wants a choice to be final turns failover off.
- Another provider may cost more than the one that failed, or be one the person did not expect: only
  providers they can already use are considered, and budgets apply to each call.
- A fresh start can cost up to six more model calls, once per request, within its limits of tokens
  and budgets.

## Alternatives considered
- **Retrying the whole job.** The queue already does it when a worker dies. For a busy provider it
  would hide what is happening and make actions again. Rejected.
- **Retrying after a partial answer.** The person has already read its beginning. Rejected, as in
  ADR-0010.
- **A circuit breaker shared by every process, in the database.** More writes on every call for a
  saving of a few calls. Rejected.
- **Raising the number of identical calls allowed.** It makes circles longer, not rarer. Rejected.
