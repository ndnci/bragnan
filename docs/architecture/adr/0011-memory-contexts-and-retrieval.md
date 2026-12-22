# ADR-0011: Memory, contexts, document ingestion and retrieval

Status: Accepted · Date: 2026-12-06

## Context
Bragnan's agent has to remember what a person tells it, keep separate subjects apart, read their
documents and cite them, and forget on request. All of this has to stay on the instance, and memory
stays private to each user unless they share it. The agent must not hallucinate memories. A secret
typed by mistake must not end up in a vector index. And an untrusted PDF must not be able to take
down or take over the worker that reads it.

## Decision

### One PostgreSQL schema, private by default
- Tables: `contexts`, `context_events`, `sources`, `chunks`, `entities`, `memory_items` (versions,
  validity, confidence, status `confirmed | inferred | hypothesis`, a `conflicts_with` link, sensitivity), `memory_mentions`,
  `relations`, `people`, `embeddings` (model, dimension and version per row) and
  `memory_tombstones`. Every table has RLS: a row belongs to its owner. A source shared to the
  workspace is readable by its members and stays writable only by its owner.
- Messages and runs carry a `context_id`, so history, memory and events can be filtered by topic.

### Contexts (topics) and the router
- Each user message is routed in a fixed order: an explicit choice by the client, then a pinned
  context, then a context named in the text, then the continuation of the conversation's current
  context, then hybrid similarity against context summaries.
- Similarity uses thresholds (`attach`, `new_below`, `margin`, `stay`) that depend on the
  embedding model. A substantial message stays in the conversation's current context only if it
  scores at least `stay` against it. `stay` is 0 for words only, because word overlap cannot tell
  topics apart reliably (a measured split did worse than keeping the topic). It equals `new_below`
  for semantic models. The defaults depend on the model family. A measured calibration in
  `instance_settings.router_calibration` overrides them (`bragnan eval calibrate --write`, see
  docs/operations/evaluation.md).
- When the scores leave the choice open (two topics too close to call, or a message related to a
  topic without reaching `attach`), the profile's light model settles it. It gets the message and
  at most three contending topics (title and summary) and answers a topic's number or `new`. Any
  other answer is ignored and the scores decide, as they do when it takes more than 2 seconds,
  when the profile has no light model, or when the budget refuses the call. Its cost is recorded
  like any other call. Clear matches and the earlier rules (choice, pin, name, continuation)
  never ask it.
- When the embedding model does not answer, routing falls back to words and judges them with the
  thresholds of words, not those of the model.
- An ambiguous match on a consequential request (one that would send, buy, delete or change
  something) makes the agent ask which subject is meant. Otherwise it picks the best match or opens
  a new context. The decision emits a `context.routed` event, which the interface shows as
  "Topic: …".
- Users can rename, pin, archive, merge and split contexts. Every change is recorded in
  `context_events`.
- A misfiled exchange is corrected from its result ("Change topic", `POST
  /api/v1/runs/{id}/topic`): the request and its replies move to another topic or a new one, the
  conversation follows so the next messages are routed there, the move is recorded as the
  person's, and the run gets a new `context.routed` event (decision `user`). Past requests are
  found from the composer (`GET /api/v1/runs/recent`, with a literal word search), which reopens
  one without a chat log on the main screen.
- The prompt keeps earlier messages from other contexts out, but always keeps the last four
  messages.

### Ingestion is isolated and idempotent
- An upload is stored, hashed and queued as `memory.ingest`. A file with the same hash is a no-op.
  A new version of a file replaces the old one and keeps the link to it.
- Text extraction (text, Markdown, HTML, email, PDF, CSV) runs in a **separate process**:
  `bragnan-worker extract <kind>`, with an empty environment and a 90 s wall-clock timeout. The
  child process sets its own limits: 60 s of CPU, 1 GiB of address space, no file writes, at most 16
  file descriptors and no core dumps. It reads the bytes on stdin and returns JSON on stdout. A
  crash or timeout marks the source `failed` with a reason, and the worker keeps going.
- Text is chunked by structure (headings, paragraphs), and each chunk records its offsets so
  citations can point back to the source. Inputs are capped at 25 MiB, and extracted text at 8 MiB.

### Embeddings: local first, explicit about remote
- Sources: a local ONNX model (`multilingual-e5-small` by default, through fastembed, built with the
  `local-embeddings` feature), or a provider's embedding endpoint. A provider that is not local
  requires `allow_remote`, because the text leaves the instance. With `off`, the system falls back to
  lexical search only. A deterministic hashed embedder exists only in test and demo modes
  (ADR-0007).
- Model files are never downloaded by Bragnan. An administrator installs them from a local
  directory with `bragnan embeddings install --from <dir>`. The command checks the expected files,
  writes `SHA256SUMS` and swaps the directory in atomically. The ONNX runtime library is loaded
  dynamically (`ORT_DYLIB_PATH`).
- Switching models is atomic. The `memory.sweep` job (every two minutes) embeds what is missing for
  the configured model. Once coverage is complete, `activate_if_covered` makes the new model active,
  deletes the old vectors and resets the router calibration. Until then, search keeps using the
  previous active model, or lexical search.
- Secrets are detected before anything is stored or sent. A memory that looks like a credential is
  refused (it belongs in the vault). In document passages, the lines that look like credentials are
  masked before embedding and before a passage reaches a prompt or an event.

### Hybrid retrieval with citations
- PostgreSQL full-text search (with the language configuration taken from the user's locale) and
  pgvector similarity each return up to 40 candidates. Both are pre-filtered by RLS and fused with
  reciprocal rank fusion (k = 60). The score is then adjusted for recency, importance and
  confidence, and near-duplicates are removed with MMR.
- The prompt receives a bounded block of results. Each result has a citation id (memory item or
  source passage). Each use is recorded (`last_used_at`) and emitted as a `memory.used` event with
  short snippets. The interface answers "why does the agent know this" from that provenance.

### Agent memory tools
- `remember` stores a fact as `confirmed` only when the user said it: the model must pass
  `user_stated`, and the words must overlap at least 60 % with the user's message. Otherwise the fact
  is stored as `inferred`. A new value for a fact the agent did not hear from the user is linked to
  the current one (`conflicts_with`) for the user to resolve, and never overwrites it silently.
- `recall` searches. `save_person` maintains people cards. `forget_memory` is a sensitive write, so
  it follows the approval policy of ADR-0009. The model can never change its own scopes or
  policies.

### Forgetting and private mode

> One conversation alone can be private since [ADR-0118](0118-private-requests.md).
- Forgetting removes every version of an item, its vectors, the relations derived from it and entities
  that only it created, and marks the summaries that covered it as stale. All of this happens in one
  transaction. A tombstone (a hash only) prevents relearning the item from other material.
  Forgetting a source or a context cascades the same way. "Forget everything" exists, with a typed
  confirmation.
- In private mode, nothing is routed, learned or remembered. Messages are marked `ephemeral` and
  are deleted by maintenance after one day.
- Export and import use a versioned JSON document of the user's own memory, contexts, people and
  notes.

## Consequences
- The same PostgreSQL instance holds both relational and vector data, so backups and RLS cover
  memory with no extra service.
- The local embedding model needs a one-time manual install and the ONNX runtime on the host. A
  container image must ship the runtime, or the administrator must choose `remote` or `off`.
- Router thresholds are only as good as their calibration. `bragnan eval` measures them per
  model on synthetic multilingual data (E-001). With words only, the router keeps one context per
  conversation unless a topic is named or pinned (F1 0.429 on the default dataset).
- Extraction costs a process spawn per document. That is accepted in exchange for isolation.
