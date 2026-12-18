# Evaluating memory and routing

`bragnan eval` measures how well this build remembers and routes, on this machine, with this
embedding model. It runs against synthetic data in a throwaway database (`bragnan_eval_<random>`),
created next to the instance database and dropped afterwards. The instance's own data is never
read or changed. No language model is called and nothing is downloaded.

## Requirements

- The `bragnan` CLI with the instance configuration (`DATABASE_URL` and the rest of the
  environment, as for `bragnan db migrate`).
- A database role allowed to create databases (the owner role used for migrations), and the
  `vector`, `pgcrypto` and `citext` extensions available (see the install guide).
- To measure a local embedding model: the CLI of the server image (or one built with
  `--features local-embeddings` and the ONNX Runtime library in `ORT_DYLIB_PATH`), and the model
  installed from **Administration → Memory search** or with `bragnan embeddings install`.

## Run

```sh
bragnan eval run --out eval-report                       # words only
bragnan eval run --embedder local:multilingual-e5-small --calibrate --out eval-report
```

| Option | Default | Meaning |
|---|---|---|
| `--seed` | 7 | Seed of the dataset. The same seed gives the same data. |
| `--users` | 5 | Synthetic users. Languages rotate: en, fr, de, es, it. |
| `--facts` | 8 | Facts per user. |
| `--noise` | 12 | Distractor memories per user. |
| `--embedder` | `none` | `none` (words only), `local:NAME` (an installed model), or `test-hash` (the hashed test double, test and demo modes only). |
| `--calibrate` | off | Also search for better topic-router thresholds. |
| `--out` | `eval-report` | Writes `report.json` and `report.md`. |

The command fails (non-zero exit) if a guarantee fails: a search returned another user's data,
or a forgotten fact came back, left rows behind or was learned again.

## What is measured

- **Retrieval.** Each user's facts are stored with distractors and an imported document. Questions
  are asked in the user's language and, for a share of them, in another language. The report
  gives recall@1, recall@5, MRR, nDCG@10 and p50/p95 latency for each strategy:
  - a recency baseline;
  - words only;
  - vectors only;
  - hybrid search;
  - three ablations: without MMR, without priors, and with entity-graph expansion.
  Results are split by same-language, cross-lingual and document questions.
- **Isolation.** Every result is checked against its owner. This includes searches made with
  another user's exact words.
- **Forgetting.** Forgotten facts must not be returned by any later search, must leave no rows
  (versions, vectors, mentions), and must not be learned again when heard once more.
- **Topic router.** Each user has one conversation that moves through three true topics. The
  report gives pairwise precision, recall and F1 of the contexts the router created against the
  true topics.
- **Light or main model.** A hand-labelled multilingual sample of requests is checked against the
  rules that may send a request to a profile's light model. The report shows how many simple
  requests the light model takes (the possible saving) and how many action or complex requests
  reach it first (each one costs an escalation; the light model can never act).
- **Resources.** The peak memory of the evaluation process and the size of the evaluation
  database.

## Calibrate the topic router

The router's thresholds depend on the embedding model. The built-in defaults are per model
family. To measure better ones for this instance:

```sh
bragnan eval calibrate --embedder local:multilingual-e5-small          # print only
bragnan eval calibrate --embedder local:multilingual-e5-small --write  # store them
```

The search tries a grid around the defaults and keeps the candidate with the best pairwise F1.
On a tie, it keeps the candidate closest to the defaults. `--write` stores the thresholds in
`instance_settings.router_calibration` under the model's name, and only if they beat the
defaults. Thresholds measured with the test double are never stored. Switching to another
embedding model resets the calibration.

## Reading the figures

- The figures are valid only for the recorded environment (CPU, memory, PostgreSQL, Bragnan
  version), the dataset parameters and the embedder. The report records all of them.
- The data is synthetic and templated. It shows regressions and compares strategies. It does not
  predict quality on real conversations.
- With `test-hash`, vector and cross-lingual figures say nothing about a real model.
- Answer quality, hallucinations and task success need a real model. They are not measured here.
