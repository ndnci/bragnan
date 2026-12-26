# ADR-0170: A person chooses how much a request thinks, and the model that answers decides what that means

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0076 (choosing a model per message), ADR-0098 (what a request is given)

## Context

Many models think before they answer. It makes a hard question better answered, and an easy one slower and more
expensive: thoughts are paid as what is written. Bragnan said nothing of it, so each model did as its maker decided, and
nobody could ask for a quick answer to a simple question, or for more thought on a hard one.

Services say it in different fields and nearly the same words (`none`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max`),
and each model takes only some of them. Some models always think, some never do, and a word a model does not take is an
error.

## Decision

- **Three choices, message by message**: Automatic, Quick and Deep, in the "+" of the composer beside deep research, on the
  web, on the phone and in the terminal (`--think`, `/think`). Automatic is where everybody starts, and sends nothing: the model does as it
  usually does.
- **The words of the services are never shown.** What a model takes and what it usually does (`Thinks`) come from the list of
  its provider: OpenRouter, Anthropic and the ChatGPT plan say it model by model. Google says it in its documentation, by
  name. One rule makes a level of it: **Quick is the lowest level under the usual one; Deep is the first from `high` up that is
  above the usual one.** When there is none, the choice would change nothing: it is not offered, and the reason is written in
  its place ("already thinks as much as it can"). A model nothing is known of is said so, never guessed.
- **It follows the model that really answers.** A request may go on with another model (ADR-0085): the level is worked out
  for each. One that cannot follow answers as usual, and the details of the request name it (`runs.thinking_unheard`).
  A model that refuses what its list announced is asked once more without it, never again in that request.
- **Deep goes to the main model**, not to the light one that answers short questions, and its reply may be longer from the
  start (16,384 tokens, then 32,768), as thoughts count in it. When the budget cannot hold that much in advance,
  the request goes on with the ordinary length.
- **Its helpers think as it does.** Titles, topics and other small calls of Bragnan do not follow it.
- **An administrator can turn the choice off** (`BRAGNAN_THINKING_CHOICE`, Administration → Features), as deeper
  thought costs more. The server refuses it then, whatever the client.

## What is left out

- **OpenAI with a key.** Its newest models take tools through the interface Bragnan uses for it (Chat Completions) only without any
  thinking, and ask for another one (Responses) for both. Until Bragnan speaks it with a key, nothing is offered there. The
  same models through OpenRouter or a ChatGPT plan follow the choice.
- **The other services** and the models of this server: their lists do not say what each model takes.

## Considered

- **Showing the levels of the model**: they differ from one model to the next, and "xhigh" says nothing to anybody.
- **A slider or a number of tokens**: the newest models refuse a number.
- **A choice kept for every message**: the model already has a usual way, and a choice made once and forgotten costs money
  for months.
- **Letting the assistant decide it**: models already think more on what is hard; asking another model first would cost
  time on every request.
