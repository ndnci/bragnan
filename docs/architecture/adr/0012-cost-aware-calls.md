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
  tools) before `context`.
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
- When the registry holds more than 12 tools, a run is offered the core tools, the tools most
  relevant to the request, and `find_tools`. Relevance is the request's word overlap with each
  tool's name and description, plus vector similarity when the instance has an embedder, so that
  it also works across languages. Tool vectors are computed once per process.
- `find_tools` returns the best tools that are not yet offered, and they become available for the
  rest of the run. The offered set is rebuilt from the transcript, so a resumed run sees the same
  tools. Discovery grants nothing: every call still goes through the permission policy
  (ADR-0009). Helpers get at most their parent's current tools, and never `find_tools`.
- With 12 tools or fewer, all of them are offered and `find_tools` is not.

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
