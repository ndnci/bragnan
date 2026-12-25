# ADR-0157: One list of what an instance can do

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0045 (the features of the code sandbox), ADR-0083 (settings of the instance), ADR-0140 (the assistant
  proposes a setting)

## Context

What Bragnan can do is turned on in several places: the code sandbox on its card, voice with a part of the server, search
on the web with a service. Each new feature adds one more. Whoever runs an instance had no place to see them all, nor a
way to say, once, which ones they want.

## Decision

- **One list, `contracts/features.json`**, read by the server, the web app, the terminal and the installer: the name of
  each feature, what turns it on, whether it is on at first, and the screen that has its details.
- **No second system.** Each feature keeps the switch it has: a setting of the instance, a switch of the code sandbox, or
  its own screen when it needs more than a switch (a key, a service to install). The list says where each one stands and
  moves that switch. `GET` and `PUT /api/v1/admin/features` do the same for programs.
- **A new feature has a switch of its own**: the setting `feature_<id>`, the variable `BRAGNAN_FEATURE_<ID>`. One entry in the
  contract makes both, and nothing else on the server has to be written for the switch itself.
- **What is on at first follows what it puts at stake.** A feature that opens a way in, or lets something out, is off and
  marked *Sensitive*: the assistant names it and gives the link, and never turns it on from a conversation. A feature that could not be tried for real is off and marked
  *Experimental*.
- **Off means gone.** The tools of a feature that is off are not given to the assistant, its addresses answer that it is
  off, and what people made with it stays for when it is on again.
- **The installer asks once** whether to keep the choices of Bragnan or to tick a list, drawn in the terminal, or numbered where it
  cannot be (`--features`, `--no-features`). The answer, `BRAGNAN_INSTALL_FEATURES`, is where each switch starts, read with the first account as for the
  browser (ADR-0153). The list of the script is compared with the contract by a test.
- **What cannot be changed says why**: set up elsewhere, no sandbox, a sandbox that does not offer it, decided by the
  environment of the server, or not covered by the role.

### The first one: an address like OpenAI's

- `POST /api/v1/openai/chat/completions` and `GET /api/v1/openai/models` let a program made for a model talk to the
  person's assistant, with an API token of theirs. It is a new way in: off until an administrator turns it on.
- **There is one model, `bragnan`.** Which one answers is what the person chose in Bragnan, with their limits, their approvals and
  their Activity: a message is a request like any other.
- **The functions of the program are refused**, and so is anything else than text: the assistant has its own tools, and
  never pretends to have used those of somebody else.
- **The conversation goes on.** These programs send everything again with each message. The digest of what the person wrote finds the
  conversation of Bragnan it goes on with. One it does not know is given to it once, with what came before.
- **What only Bragnan draws is written out**: whole lines leave as they are written, and a chart, a table or a form
  leaves as text once the answer is whole.

## Consequences

- A switch that people have for themselves is not in this list: it will come with the first feature that needs one.
- The names in English are in the contract and in the catalog; a test compares them.
