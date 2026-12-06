# Local embeddings

Bragnan uses embeddings to find memories, topics and document passages by meaning as well as by
words. You can choose where they are computed:

| Mode | Where the text goes | Setup |
|---|---|---|
| `local` (recommended) | Nowhere: an ONNX model runs inside the worker | Install the model once (below) |
| `remote` | To the embedding endpoint of a provider you connected | **Administration → Memory search**, and turn on *allow remote* when the provider is not on your network |
| `off` | Nowhere | Search uses words only (PostgreSQL full-text search) |

Bragnan never downloads a model by itself. You choose the files, check them and install them.

## Requirements

- A worker built with the `local-embeddings` feature:
  `cargo build --release -p bragnan-worker --features local-embeddings`.
- The ONNX Runtime shared library (`libonnxruntime.so`, `.dylib` or `.dll`), version 1.24 or newer,
  from your distribution or from the official ONNX Runtime releases. Point the worker to it:
  `ORT_DYLIB_PATH=/usr/lib/libonnxruntime.so`.
- Optional: `ORT_INTRA_OP_NUM_THREADS=2` caps the CPU threads the model uses.

## Install a model

1. Get an ONNX export of the model. The default is `multilingual-e5-small`, which covers about 100
   languages with 384 dimensions and needs roughly 500 MB of RAM. The directory must contain
   `model.onnx`, `tokenizer.json`, `config.json`, `special_tokens_map.json` and
   `tokenizer_config.json`.
2. Install it on the instance. The command checks the files, writes `VERSION` and `SHA256SUMS`, and
   swaps the directory into `<storage>/models/embeddings/<name>` in one atomic step:

   ```sh
   bragnan embeddings install --from /path/to/multilingual-e5-small --activate
   ```

3. Check progress:

   ```sh
   bragnan embeddings status
   ```

The worker computes the missing vectors in the background (the `memory.sweep` job runs every two
minutes; `bragnan embeddings reindex` starts it now). Search keeps using the previous model, or
words only, until **every** text has a vector for the new model. Then the new model becomes active,
the old vectors are deleted, and the topic router's calibration is reset.

## Other commands

| Command | Effect |
|---|---|
| `bragnan embeddings use <name>` | Switch to another installed model. The switch happens once coverage is complete. |
| `bragnan embeddings off` | Search with words only. Existing vectors stay until another model takes over. |
| `bragnan embeddings install --from <dir> --name <name> --version <v>` | Install another model, or a new version of one. Change `--version` whenever the files change, so old vectors are rebuilt. |

Administrators can make the same choices in **Administration → Memory search**.

## Privacy

- Lines in document passages that look like credentials are masked before they are embedded.
  Memories that look like credentials are refused.
- In `remote` mode, the text of memories, topic summaries and document passages is sent to the
  provider. Use it only with a provider you trust, or one on your own network.
