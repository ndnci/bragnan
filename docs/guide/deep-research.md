# Deep research, and what a request may spend

An ordinary question takes a few steps. Some work takes far more: reading thirty sources, comparing them,
checking a figure again. Bragnan gives such a request more room, and lets you say how much it may spend.

## Deep research

Turn it on for one request in the composer: **+** → **Deep research**, then send. The assistant can also turn
it on by itself when a request turns out bigger than it looked; it says why, and the reason is in the
request's details.

While it is on, the request:

- may work much longer: more turns, more actions, more tokens and more helpers (the limits below);
- sends its helpers side by side, a few at once, instead of one after the other;
- tells you how it is going now and then, in the app and in the [chat app](chat-apps.md) the request came from;
- aims for a whole answer in about fifteen minutes, and goes beyond only for what would change it;
- gives each helper eight minutes at most: it then gives what it has, so that one slow part does not hold up the others;
- takes short notes of its older work when it grows long, so that the model keeps what it found and your
  instructions stay word for word.

To find and read its sources, the assistant searches the web and scientific papers, and reads pages, PDF
and office documents, yours and those it finds. An administrator chooses the search service:
[Web search and scientific papers](../operations/web-search.md). To compute, simulate or chart what it
found, it uses the [workshop](workshop.md) and its science kits.

You can turn it off in the request's details at any time. Once you have turned it off, the assistant cannot
turn it back on for that request.

Deep research needs the **Deep research** capability of your [role](roles.md). An administrator can also keep
the assistant from turning it on by itself.

## Watching its helpers

When a request gives parts of its work to helpers, you see them around the sphere: a flame for each, tied
to it by a thread. Those at work move, those that are done turn green, and one that failed or was stopped turns red. Point
at a flame to read what its helper does. Past twelve, they become one crown with their number.

Press a flame, or the number on a phone, to open **Helpers at work**:

- **Network** shows the request in the middle and its helpers around it; **Table** lists what each one used: actions,
  context, tokens, cost and time;
- a search, a state and an order find one among hundreds;
- a helper opens on its own steps;
- **Stop this helper** stops it alone. The request goes on without it, and its answer says what is missing.

Helpers know what the others are doing. When one finds something that changes the part of another, or spares it work, it tells them, and you
see it in the steps of both. **My Bragnan → Assistant → Requests that work together** turns this off.

In the terminal: `bragnan requests helpers`, and `--stop 3` for the third one.

## A budget and a time for one request

**+** → **Budget of this request** sets how much the request may spend, in the currency of the instance, and,
if you want, how long it may work. Only the time it works counts, not the time it waits for you. Both can be
changed after sending, in the request's details. The details show what it has spent so far.

The budget counts what the request and its helpers spent. It comes on top of the limits of your role and of
the instance: it can lower what a request may spend, never raise it above them.

## When a request reaches a limit

A request you started in the app does not stop at a limit: it pauses, with everything it found, and tells
you which limit it reached. A notification and the inbox say so too. You then choose:

- **Give it more**: the limits of the instance once again, as much as it already had;
- **Change the budget or the time**, when the limit was yours;
- **Give me what you have**: it writes its conclusion from what it found, without starting anything new.

In [fast mode](fast-mode.md), a request never waits at a limit: it answers with what it has.

### Fewer stops

- **When the same limit stops three of your requests in a week, Bragnan proposes better values**, made from what those requests
  used: in the inbox, and under the request that waits. Accept them, choose others, or keep the limit. If your role does
  not cover the limits, one press sends them to the administrators. In **My Bragnan → Assistant → Learning from your
  corrections**, you can turn these proposals off.
- **A request can go on by itself**: in **My Bragnan → Assistant → When a request reaches a limit**, choose how many times, up to 10.
  Each time it may use as much again, so it can cost more; nobody goes on without choosing it. Your budget, the time
  you gave the request and the limits of your role still stop it. After the last time, it waits for you. In the terminal:
  `bragnan settings set go-on-alone 3`.

A request started by an automation or from a chat app ends at a limit with a summary of what it did, as
nobody is there to answer. The limits of your role and the budgets of the instance always end a request:
nobody can raise them from the request. When you let requests go on by themselves, these ones do too before they end.

### Going on afterwards

When a long request was stopped or reached a limit, write **Continue** in the same conversation, or ask for what is already done. The
new request knows the plan, the notes and what each helper found: nothing is searched or paid twice.

## The limits of the instance

In **Administration → Shared models → What one request may use** (a request that pauses at a limit has a button that
opens it, for those who may change it):

| Setting | Ordinary request | Deep research |
|---|---|---|
| Model turns | 12 | 60 |
| Actions | 40 | 300 |
| Thousands of tokens | 400 | 4,000 |
| Helpers | 3 | 20 |
| Helpers at once | 3 | 4 |
| Minutes of work | none | 120 |

and whether the assistant may turn deep research on by itself (on by default). A deep research never has less than an ordinary request: when
you raise a limit of the ordinary ones above its own, it has it too. Each step sends the whole work to the model again: what
the provider still had of the step before counts for a tenth. See
[Settings](../operations/settings.md).
