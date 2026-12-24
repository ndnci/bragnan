# Local embeddings

Bragnan uses embeddings to find memories, topics and document passages by meaning as well as by
words. You choose where they are computed in **Administration → Memory search**:

| Choice | Where the text goes | Setup |
|---|---|---|
| **On this server** (recommended) | Nowhere: a model runs inside the worker | One button (below) |
| **A provider** | To the embedding endpoint of a shared provider | Choose it, and allow private text when the provider is not on your network |
| **Words only** | Nowhere | Nothing: search uses PostgreSQL full-text search |

## At the install

The installer asks, on a first install, whether to download the recommended model (`--memory-search` says yes without
asking, `--no-memory-search` no). The worker downloads it once the first account is made. If the question was not
answered there, the first steps in the browser ask it.

## Install a model with the button

1. Open **Administration → Memory search**, tab **On this server**.
2. The page lists the models Bragnan knows, rated for this server (suited, limited, not
   recommended) from the worker's cores and memory and the free disk space:

   | Model | Languages | Download | Memory while in use | Licence |
   |---|---|---|---|---|
   | Multilingual E5 small (recommended) | about 100 | 118 MB | about 820 MB | MIT |
   | MiniLM L6 (light) | English | 23 MB | about 270 MB | Apache-2.0 |
   | Multilingual E5 base (precise) | about 100 | 280 MB | about 1.1 GB | MIT |

3. Choose **Install**. The confirmation names the size, the host the files come from
   (huggingface.co) and the licence. Nothing is downloaded before you confirm.
4. The worker downloads the files, shows its progress on the page, checks every file against the
   size and sha256 pinned in Bragnan's catalog, and moves the model into place in one step. You can
   leave the page, or cancel.
5. If memory search had no model, it uses this one at once. Otherwise choose **Use**. Either way,
   the worker indexes every text again in the background; search keeps the previous model (or
   words) until every text has a vector, and the page shows how far it is.

Removing the model in use asks first: search then goes back to **Words only**, until you choose another model. In the
terminal, choose another model or words only first.

When a download fails, the page says why (the host did not answer, a file was not the expected
one, the disk is full…) and **Try again** fetches only the files still missing. A worker that
restarts discards a download nobody will finish.

## What the server needs

- The published `bragnan-server` image (amd64 and arm64) has everything: a worker built with the
  `local-embeddings` feature and the official ONNX Runtime library (`ORT_DYLIB_PATH` points to it).
- The worker must reach `huggingface.co` and its download host over HTTPS while it installs a
  model. Nothing else is downloaded, and the model then works without the internet.
- Memory: see the table above. The default worker limit of the Compose install (2 GB) fits the
  recommended model; give the worker 3 GB in **Administration → Server** (`BRAGNAN_WORKER_MEMORY`) for the precise one. The model
  runs only in the worker: the API asks it for the vector of each search question, so the API
  needs no more memory.
- Models are stored in `<storage>/models/embeddings/<name>`, on the volume the API and the worker
  share.

If you build the image yourself, the default build includes the feature and ONNX Runtime;
`--build-arg FEATURES=` leaves them out, and the page then says that this server cannot run
models.

## From the command line

The CLI uses the same catalog and the same checks:

| Command | Effect |
|---|---|
| `bragnan embeddings status` | The settings, the installed models, the catalog and how much is indexed |
| `bragnan embeddings install [--name <model>] [--activate]` | Download and install a model of the catalog (default: `multilingual-e5-small`) |
| `bragnan embeddings install --from <dir> --name <name> --version <v>` | Install a model you prepared (no download). Change `--version` whenever the files change, so old vectors are rebuilt |
| `bragnan embeddings use <name>` | Switch to another installed model |
| `bragnan embeddings remove <name>` | Remove an installed model (not the one in use) |
| `bragnan embeddings off` | Search with words only. Existing vectors stay until another model takes over |
| `bragnan embeddings reindex` | Compute the missing vectors now instead of at the next sweep (every two minutes) |

A directory given with `--from` must contain `model.onnx`, `tokenizer.json`, `config.json`,
`special_tokens_map.json` and `tokenizer_config.json`; the page lists it as added by hand.

## Privacy

- Lines in document passages that look like credentials are masked before they are embedded.
  Memories that look like credentials are refused.
- With a provider, the text of memories, topic summaries, document passages and search questions
  is sent to it. Use it only with a provider you trust, or one on your own network.

See ADR-0011 (memory and retrieval) and ADR-0062 (models installed from the app).
