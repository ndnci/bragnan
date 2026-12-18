# Models and costs

## Providers

| Kind | What it is |
|---|---|
| OpenAI, Anthropic, Gemini, Mistral, DeepSeek, OpenRouter | hosted services, with your API key (OpenRouter also in one click) |
| OpenAI-compatible | any server that speaks the OpenAI chat completions API: vLLM, LM Studio, LiteLLM… |
| Ollama | models on your own hardware |
| ChatGPT plan | your ChatGPT plan, after you sign in with ChatGPT: see [Use a subscription you already have](subscriptions.md) |

Each kind declares what it can do (tools, images, embeddings, audio). A request that needs
something a model cannot do is refused before it is sent, with the reason. Calls go through the
egress guard. A server on a private address is reached only if an administrator allowed it.

### Adding one

**My Bragnan → Models → Add a provider** (or **Administration → Shared models** for everyone)
walks you through it: choose the service, make a key on its site (the dialog links to the page
where keys are made), paste it. Bragnan **tests the key before saving it**, by asking the service
for its list of models, a call that costs nothing. A key the service refuses, or one whose account
has no credit left, is not saved, and a new key never replaces one that works until it passes the
same test. A server of your own (Ollama, OpenAI-compatible) may just be switched off: if it does
not answer, **Save anyway** keeps it, to test later.

Until a model is connected, the sphere breathes a soft red and says so beside it, with a button
that opens this dialog. A message sent meanwhile stays in the composer, and the same dialog opens.

### Sharing a provider

A provider is yours alone unless an administrator shares it: then everyone on the instance can
use it, on the administrator's key, without seeing it. In **Administration → Shared models**, an administrator
turns **Share with everyone** on or off for their own and the shared providers at any time.

Turning it off makes the provider the administrator's own. Bragnan first says how many other
people, workspaces and voice settings use it. Their choices are kept but skipped: the next model
of their list answers, else the default provider, and nobody else sees the provider's prices. If
it is shared again, their choices work as before. Three providers stay shared: the one memory
search uses (choose another for it first), one on a private address such as a local Ollama (only
shared providers may reach one), and the one included by your host.

### A provider included by your host

Whoever hosts your instance can include model access. My Bragnan → Models then shows a provider
marked **Included**: it works without a key of yours, and nobody changes or removes it from the
interface. You can still add your own provider, which is then used for you instead.

If you host for others, or want one provider for a whole family or team, set
`BRAGNAN_MANAGED_PROVIDER_URL` (the base URL of an OpenAI-compatible API, `https://`),
`BRAGNAN_MANAGED_PROVIDER_KEY_FILE`, and preferably `BRAGNAN_MANAGED_PROVIDER_MODEL`; the name
shown comes from `BRAGNAN_MANAGED_PROVIDER_NAME`. The provider appears when the server starts,
follows the settings at each start, and goes away when the URL is removed.

To spare people the choice of a model, name one for each profile below with
`BRAGNAN_MANAGED_PROVIDER_MODEL_ECONOMICAL`, `BRAGNAN_MANAGED_PROVIDER_MODEL_BALANCED` and
`BRAGNAN_MANAGED_PROVIDER_MODEL_PERFORMANCE` (one left out uses `BRAGNAN_MANAGED_PROVIDER_MODEL`),
and a light model for simple requests with `BRAGNAN_MANAGED_PROVIDER_MODEL_LIGHT`. They apply to
everyone who chose no models of their own; My Bragnan → Models shows them.

## Profiles and fallbacks

Four profiles say how the agent trades cost against quality:
- **economical**;
- **balanced** (the default);
- **performance**;
- **local and private**, which uses only local models and fails rather than leave your
  infrastructure.

Your choice wins over your workspace's.

For each profile you can list up to five models in order. The next one is tried only when a model
fails before producing anything, and you see the switch. Fallbacks are never silent.

## Prices: entered, never invented

Provider prices change and depend on your contract, so Bragnan ships none. In
**My Bragnan → Usage & budgets** for your own models, or **Administration → Limits & prices** for
the shared ones, enter the price per million tokens of the models you use (input, output,
and cached input when the provider discounts it), with the date it applies from. Each call is
priced with the price in force when it happened.

A model without a price has an **unknown** cost, shown as such, never as zero. When a provider
does not report token counts, Bragnan estimates them and marks the call as estimated.

## Prompt caching

Most of a request repeats from one call to the next: the instructions, the tools, the conversation
so far. Bragnan sends what repeats first and what changes (the date, what it remembers for this
request) last, so that providers can reuse it at a lower price. Most providers do this by
themselves. Claude models, directly or through OpenRouter, need to be asked, and Bragnan does it
for you. They bill the first write a little more than plain input: enter that price too if you
want exact costs. Short conversations are under the size providers cache.

## Budgets

A budget limits money, tokens or both, for the instance, a workspace, a person or Bragnan. It
covers a day, a week, a month or the whole history. Each budget has an alert threshold, and is
either:
- **hard**: calls that would exceed it are refused;
- **soft**: it only alerts.

The check happens in the database before each call, under a lock. Several runs at once cannot
overspend together.

## Seeing what it costs

[Statistics](../operations/statistics.md) shows cost, tokens and runs per day. It breaks them down
by model, provider, agent, workspace and person, and shows what caching saved. You can export them
as CSV or JSON.
