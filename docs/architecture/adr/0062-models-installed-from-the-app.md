# ADR-0062: Models are installed from the app by the worker, from a pinned catalog

Status: Accepted · Date: 2026-12-17

## Context
Memory search finds texts by meaning with an embedding model (ADR-0011). A model on the server
keeps every text on it, but installing one asked an operator to build the worker with a feature,
find ONNX Runtime, download five files, check them and type `bragnan embeddings install`. The
settings page told administrators to run that command. Most never did, and search stayed with
words only.

A model also takes memory: the multilingual model we recommend holds about 650 MB once loaded and
reaches about 820 MB while it indexes, most of it its tokenizer of 250,000 words. The default
Compose limits are 1 GB for the API and 2 GB for the worker, and the installer accepts a server of
2 GB.

## Decision
- **The engine is in the published images.** The worker and the CLI of the server image are built
  with `local-embeddings`, and the image carries the official ONNX Runtime release (1.31.1 for
  amd64 and arm64, checked against its sha256) with `ORT_DYLIB_PATH` pointing to it. The API is
  built without it. A build without the engine says so in the app (`build`, `library`), and the
  install button is off with that reason.
- **A catalog in the repository.** `crates/memory/embedding-models.json` lists three models:
  Multilingual E5 small (recommended, many languages, MIT), MiniLM L6 (light, English, Apache-2.0)
  and Multilingual E5 base (precise, many languages, MIT). Each names its page, its licence, its
  languages, its dimensions, the memory and cores it needs, and every file with a URL at a fixed
  revision of its repository, a size and a sha256. A test checks that every entry is pinned. The
  files are the publishers' own int8 ONNX exports: they search as well as the full precision
  files in `bragnan eval` and take half the memory.
- **The worker installs.** An administrator's click queues a `memory.install_model` job, once per
  model (a lock and the live job make a second click a no-op). Nothing is downloaded before the
  click, and the confirmation names the model, its size, the host it comes from and its licence.
  The worker downloads through the egress guard (public HTTPS only, every redirect checked again),
  checks each file's size and sha256, writes into a staging directory beside the model and moves
  it into place in one rename. Files already checked are kept, so a retry fetches only what is
  missing; a file that is not the expected one is deleted. A failure is stored as a short code
  (`no_answer`, `checksum`, `disk_full`…) that the page explains. A cancelled job stops the
  download; a worker that starts discards staging nobody will finish.
- **What happens next is said.** When search has no model, the first model installed is used at
  once. Otherwise the page offers Use: the texts are indexed again in the background, search keeps
  the previous model until every text has a vector, and the page shows how far it is. A model in
  use cannot be removed, and the button says why.
- **The model runs once, in the worker.** The worker loads it for indexing. The API, which needs a
  vector for each search question, asks the worker over PostgreSQL `NOTIFY` and waits up to four
  seconds; without an answer, search uses words for that question. The worker reports in its
  heartbeat whether it can run models and its cores and memory, which the page uses to rate each
  model as suited, limited or not recommended for this server.
- **The CLI uses the same code.** `bragnan embeddings install` downloads a catalog model with the
  same checks, or installs a directory an operator prepared (`--from`), which the page then lists
  as added by hand.

## Consequences
- The server image grows by the ONNX Runtime library (about 25 to 30 MB depending on the
  architecture). Nothing is downloaded at build time beyond that library.
- Memory search on the server works on the published images with one click, on amd64 and arm64.
- Search questions wait for the worker: if it is stopped, search uses words until it is back.
- A vector records the model's version (the first characters of its pinned revision), so vectors
  made with other files are never mixed with new ones.
- Other models (a GPU, another runtime) stay with the providers of ADR-0011.
