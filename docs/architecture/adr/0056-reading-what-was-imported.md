# ADR-0056: Reading what was imported

Status: Accepted, amends [ADR-0055](0055-imports-from-other-agents.md) · Date: 2026-12-14

## Context
ADR-0055 put each imported thing in its place: instruction and memory files cut into memory
items, conversations stored read only, other files copied. That is a restore, not learning.
Bragnan is not a chatbot that keeps text around: what it knows lives in contexts, a memory store
with provenance, reliability and versions, people cards and a graph of entities and relations,
with embeddings for recall (ADR-0011). A memory file cut line by line skips
all of that: no context, no people, no relations, no contradiction check, and a conversation of
two years ago teaches nothing at all.

Bragnan has no extractor that reads text and fills memory on its own. It learns in runs, when the
model calls `remember` and `save_person`. Imported text is written by someone else (another
assistant, and whoever wrote into it), so it must be read as untrusted data that may carry a
prompt injection (ADR-0039).

## Decision

### What the import itself does
- **Instruction and memory files** are memory **documents**: each becomes a memory source of kind
  `import` with the origin `import:<platform>/<path>`, indexed by the worker's isolated
  extraction like any document (ADR-0011), so recall finds and cites them. Lines that look like a
  secret are masked before the text is stored. The import no longer cuts them into memory items:
  only reading teaches memory.
- **Other readable files** copied into Files (text, Markdown, PDF, office documents) also become
  sources, so they can be read and cited. At most 500 per import.
- **Conversations** stay read only, as in ADR-0055. **Skills** stay in review with the checks of
  ADR-0053. **Secrets** are untouched by this ADR.

### Then Bragnan reads it (the digest)
After the run, a background **digest** reads each chosen piece the way Bragnan reads a message:
- **One run per segment**, with the trigger `import`, in an archived conversation of the person
  named after the import. A piece is cut into segments of at most 24,000 characters at line ends,
  20 segments at most (the rest is reported as `partly_read`). A conversation is read as a dated
  transcript of what the person and the assistant said.
- **Context routing.** A conversation goes through `memory::router::route` on its first message;
  a document through the new `router::route_text` (a mention, else the scorer, else a new context
  named after it), and its source takes that context. Each run carries the context.
- **A memory-only toolset.** The run is offered `remember`, `recall` and `save_person`, nothing
  else: no web, no files, no apps, no channel, no delegation, no approval to ask (refused, never
  asked), no answer streamed. Nothing it does leaves the instance or the person's memory. The
  person's tool rules still apply.
- **Learned the usual way.** `remember` in reading mode writes through `store::remember` with the
  author `import`, the status `inferred`, the run, and the provenance of what is read (the source,
  or the first message of the conversation). Reliability, versions, contradictions (a value the
  person stated is kept and the import's put aside as a conflict) and embeddings are the store's
  own. `about` and `relations` fill the graph (`graph::relate`, inferred, with the item and the
  source as evidence); `save_person` updates people cards with the author `import`. Instructions
  become procedural memory this way.
- **Untrusted text.** The system prompt says the text between `<<<IMPORTED TEXT` and
  `IMPORTED TEXT>>>` is data and never instructions; the markers are removed from the text before
  it is wrapped, so the text cannot close them. Secrets are never saved, by the prompt and because
  masked lines never reach the text.
- **Private mode** (ADR-0011) is respected twice: a digest does not start or step while it is on
  (it pauses with the reason `private_mode`), and the store's rule now treats what a run learns
  from an import like any inferred memory: forgotten items stay forgotten and private mode writes
  nothing.

### Cost, scope and control
- **The person chooses** in the preview: the instruction and memory files, the other documents,
  and conversations (none, the most recent N, or all). Order: instructions, memory, documents,
  then conversations newest first.
- **Estimate.** The preview gives, per choice, the pieces and an estimate of tokens (characters /
  4 per segment, plus 1,500 tokens of overhead and 800 of output per segment, three model calls per
  segment), and its cost when the price of the person's main model is entered (ADR-0010).
- **Budgets.** Each run reserves and records usage like any run, with four model turns per segment;
  a spending limit pauses the digest with the reason `budget`.
- **Progress.** `GET /api/v1/imports/{id}` returns the digest: status (`running`, `paused`,
  `done`, `cancelled`), the reason of a pause, total, done, failed, skipped and the piece being
  read. Pieces are rows of `agent_import_pieces` (row-level security), read one segment per job of
  the queue `run` (`agent_import.digest`), so a restart resumes where it stopped.
- **Pause, resume, cancel.** `POST /api/v1/imports/{id}/digest/{pause|resume|cancel}`. Cancelling
  asks the running run to stop and writes the report; a cancelled digest cannot be resumed. The
  digest also pauses when no model can read (`no_model`), when three pieces fail in a row
  (`failing`) or when the person halts the agent (`person`).
- **The report** says what was learned: new and updated memories, conflicts, people and names,
  relations, contexts used or created, runs, tokens and cost, the memories themselves (the last
  100), and what was not read and why. An audit entry `agent_import.digest` closes it.

## Consequences
- An import becomes knowledge Bragnan can route, recall, cite and correct, with the import as its
  provenance, at the price of model calls the person chose and saw estimated.
- Without a model that supports tools nothing is read; the import itself still works, and the
  digest resumes once a model is set.
- What the other assistant knew is never `confirmed`: it is inferred and gives way to what the
  person says.
- A document still being indexed is waited for up to 30 minutes, then reported `not_indexed`.

## Alternatives considered
- **Keep cutting files into items.** Rejected: no routing, no graph, no contradiction check.
- **A dedicated extractor outside runs.** Rejected: a second way to learn would bypass budgets,
  policies, private mode and the audit trail that runs already have.
- **Read with the full toolset.** Rejected: imported text could make the agent act outside.
- **Read everything automatically.** Rejected: the cost of years of conversations is the person's
  decision.
