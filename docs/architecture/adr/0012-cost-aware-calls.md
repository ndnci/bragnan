# ADR-0012: Cost-aware model calls: prompt caching, tool subsets and a light model

Status: Accepted · Date: 2026-12-07

## Context
Most of the cost of an agent comes from input tokens that repeat on every call: the system
instructions, the tool definitions and, in a tool loop, the whole conversation so far. As
connectors and plugins arrive, the tool list grows, and so does the cost of every call. Many
requests are simple questions that a cheaper model answers just as well, but a cheaper model is
also more likely to make mistakes when it acts. The goal is the lowest cost **per task done
right**, with no hidden trade-off and no untested magic thresholds.

## Decision

### Stable prefix first, so providers can cache it
- The system prompt has two parts. `system` stays the same across one user's calls: identity,
  language, rules and tool usage. `context` holds what changes per call: the date and time,
  private mode, an ambiguity note and retrieved memory. Adapters always send `system` (and the
  tools) before `context`. (Since 2026-12-17, `context` comes after the conversation: see the
  addendum.)
- Anthropic: one cache breakpoint at the end of the stable system text, which caches the tools
  together with the system text. Inside a tool loop (when the messages already contain tool
  results), a second breakpoint goes on the last message, because the next call repeats it. A
  first call never pays for a cache write on the messages.
- OpenAI-compatible APIs and Gemini cache prefixes automatically. Putting the stable part first is
  what makes their caching work.
- Usage records include cache reads (`cached_tokens`) and cache writes (`cache_write_tokens`).
  Prices can include a cache-write rate. Without one, writes are billed at the input price. A run
  reports exactly what the provider reported.

### A bounded, relevant tool list with controlled discovery
- When the registry holds more than 13 tools, a run is offered the core tools, the tools most
  relevant to the request, and `find_tools`. Relevance is the request's word overlap with each
  tool's name and description, plus vector similarity when the instance has an embedder, so that
  it also works across languages. Tool vectors are computed once per process.
  Since 2026-12-23 the words are also compared with the tool's name and sentence in the person's
  language, from the catalogs of the screens, and the better of the two counts. A word weighs what it tells
  apart, so that no language needs a list of small words; Chinese, Japanese and Korean are compared by pairs of
  characters.
- `find_tools` returns the best tools that are not yet offered, and they become available for the
  rest of the run. The offered set is rebuilt from the transcript, so a resumed run sees the same
  tools. Discovery grants nothing: every call still goes through the permission policy
  (ADR-0009). Helpers get at most their parent's current tools, and never `find_tools`.
- With 13 tools or fewer, all of them are offered and `find_tools` is not. (It was 12 until
  `rename_topic` became a core tool: the room left for the tools of the request stays the same.)

### An optional light model that never acts
- A profile may name one light model next to its ordered models (`model_routes.light`). It needs
  at least one main model.
- `tiering::assess` sends a request to the light model only when every rule passes: no image, at
  most 400 characters, no ambiguous topic, no action word (the same multilingual list the context
  router uses), no code block and no list of steps. Each decision emits `model.routed` with a
  reason code (`simple`, `action`, `long_request`…), and the run card shows it.
- The light model may only use plain-read, low-risk tools. If its turn asks for anything else (a
  write, an external effect, a sensitive tool, delegation, a plan, or an unknown tool), the turn
  is discarded unexecuted and asked again of the main model. This emits `model.routed` with
  reason `escalated`. The discarded call is still recorded and billed: costs stay honest.
- A light model that cannot use tools is ignored when the main model can. A failure of the light
  model falls back to the main models (ADR-0010).

## Consequences
- Repeated prefixes become cache reads where the provider supports caching. Savings depend on the
  provider and are measured from reported usage, never estimated in advance.
- Tool selection can hide a useful tool. `find_tools` and the "not available, use find_tools"
  message let the model recover, at the cost of one more turn.
- An escalation costs one extra light call. `bragnan eval` checks the routing rules on a
  hand-labelled multilingual sample: which simple requests the light model takes, and which action
  or complex requests reach it first. It found missing German and Italian action words, which have
  been added. Success rate, cost and latency per task need a real model and provider keys, so no
  savings are claimed. The 400-character limit and the 12-tool limit are parameters, not findings.

## Addendum (2026-12-17): the conversation is part of the prefix, and Claude through OpenRouter

Two things kept most calls from using a cache. The date, the time and retrieved memory came right
after the stable instructions, before the conversation, so a conversation never matched the one of
the minute before. And Claude models used through OpenRouter got no breakpoint at all, so nothing
was cached.

- **Order**: the tools, `system`, the conversation, then `context`. This replaces "`system` before
  `context`" above. Every adapter adds `context` at the end of the latest request the person
  wrote, and it stays there while tools run. It is neither a message of its own (some servers
  refuse a user message right after a tool's answer) nor a system message in the middle of the
  conversation (many refuse that too).
- **Trust**: `context` carries Bragnan's own instructions, and it now travels inside a user turn.
  It is wrapped in `<bragnan_note>` tags that the stable instructions explain. The tag's name is
  rewritten wherever else it appears (messages, files, tool results, retrieved memory), so that
  no outside text can pass for a note or close it early. Retrieved memory is still introduced as
  data, not instructions.
- **OpenRouter**: models that cache only when asked (Claude, and the Qwen models its documentation
  lists) get the same `cache_control` breakpoints as the Anthropic adapter, whatever the alias
  (`~anthropic/…`) or variant (`:nitro`). Other models there cache by themselves. No other
  OpenAI-compatible server is ever sent the field. Cache writes are read from
  `prompt_tokens_details.cache_write_tokens`; like cache reads, they are part of `prompt_tokens`.
  A first system message that no longer changes also helps OpenRouter keep a conversation on the
  same provider, whose cache is warm.
- **A breakpoint at the end of the latest request**, for models that need one, only when the next
  message will most likely repeat it: the conversation already has an answer, all of it is in the
  request, and the tools are not chosen per request. A cache write costs more than plain input, so
  it must have a chance to be read. A first message still pays for no write on its messages.

What still limits reuse between two messages: with more than 13 tools, the offered set follows
each request, and the tools come first in the prefix. Calls of the same run share their prefix;
the next message shares it only when it gets the same tools. Keeping the set steady within a
conversation would trade tool relevance for cache reads and is left for a measured decision.
Attached files are also sent in full only with the message that brings them.

Sources: [OpenRouter, prompt caching](https://openrouter.ai/docs/guides/best-practices/prompt-caching),
[Anthropic, prompt caching](https://platform.claude.com/docs/en/build-with-claude/prompt-caching).
