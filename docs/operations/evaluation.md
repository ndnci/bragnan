# Evaluating memory, routing and the phrase that wakes Bragnan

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
  true topics, and the share of messages filed with their topic's majority. A second run gives
  the same users six topics, three of them close to the first three (the bathroom after the
  kitchen, a cycling race after a marathon, a mortgage after taxes): the cases where similarity
  alone hesitates.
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

## Held in CI

The router may not get worse. On every pull request:

- words only and the test double are held above floors set just under what they measure (they
  are deterministic): `crates/evals/tests/router_floor.rs`;
- the default local model, Multilingual E5 small, runs on the same conversations with the ONNX
  Runtime of the server image (job **Topic router**): `crates/evals/tests/router_local_model.rs`.

Measured on seed 7, five users (one per language):

| Path | Distinct topics: F1 / accuracy | Close topics: F1 / accuracy |
|---|---|---|
| Words only | 0.429 / 0.333 | 0.231 / 0.167 |
| Test double | 0.398 / 0.400 | 0.231 / 0.192 |
| Multilingual E5 small | 0.528 / 0.717 | 0.299 / 0.417 |

Words only keep a running conversation in its topic on purpose (`stay` is 0), so their figures
stay low. Close topics are where the light model's arbitration helps (ADR-0011); it needs a
real model, so it is not part of these runs. A change that routes better raises the floors in
the same commit.

### With a real model

`node scripts/live-check.mjs filing` sends 35 short messages in several languages to an instance of the
development VM, as one person would: a holiday, then a car, back to the holiday, a new topic close to an
old one. It counts those filed in the topic a person expects. It costs a few cents, and is not part of
the checks of a pull request.

With DeepSeek V4 Flash (OpenRouter), on 2026-12-23, on the code of version 0.9.0: **29 of 35, then 30 of
35**. Two runs are few, and one message more or less means nothing. Most of the messages filed elsewhere
could go in either topic; one was plainly wrong (a question on brake fluid filed with a trip to Portugal).
A person moves a message with one press, on the line that says where it was filed.

## The phrase that wakes Bragnan

The engine that listens for the phrase (ADR-0146) runs on the device, and nothing measures it on an instance. These figures
were taken once, on 2026-12-24, with sherpa-onnx 2.0.4 and its model `zh-en-3M`, outside of the checks of a pull request.

**Is it heard?** Voices of Piper said "Ok Bragnan" as people do in the app: a few times to be learned, then six more times, at
several speeds, once in a quiet room and once with other voices around (10 dB under the phrase). Each cell is how often the
phrase was found in 100, quiet / with voices around, for the three levels of **How easily it wakes**.

| Language | Times said | Low | Normal | High |
|---|---|---|---|---|
| English | 36 | 83 / 67 | 83 / 67 | 83 / 67 |
| French | 24 | 79 / 67 | 83 / 75 | 83 / 75 |
| Spanish | 24 | 50 / 25 | 54 / 33 | 54 / 33 |
| German | 18 | 50 / 44 | 61 / 56 | 72 / 56 |
| Arabic | 6 | 100 / 50 | 100 / 50 | 100 / 67 |
| Italian | 6 | 100 / 33 | 100 / 33 | 100 / 50 |
| Portuguese | 6 | 50 / 50 | 50 / 50 | 50 / 50 |
| Russian | 6 | 83 / 67 | 83 / 83 | 83 / 83 |
| Turkish | 6 | 33 / 0 | 67 / 17 | 83 / 33 |

- With six times said, one miss is 17 in 100: the last five lines only tell whether it works at all.
- Voices that the engine hears badly are counted here. In the app they do not pass the trial, which wants the phrase three
  times in a row: a person whose phrase was kept is heard more often than this.
- They are made voices, not people, and no other language was tried.

**Does something else wake it?** Real people reading aloud in eight languages (LibriSpeech and FLEURS):

- at the normal level, 5.35 hours listened to for the phrase as 18 of these voices say it: one false alarm in all, the
  phrase of a Spanish voice on an Arabic sentence;
- at each of the three levels, 0.8 hours with the phrases of 17 voices together: none.

That is reading, not a television or a dinner. **Low** is there for a room where it wakes by mistake.

**What it uses**: about 4 % of one core of a laptop in Chromium, microphone included.

## Reading the figures

- The figures are valid only for the recorded environment (CPU, memory, PostgreSQL, Bragnan
  version), the dataset parameters and the embedder. The report records all of them.
- The data is synthetic and templated. It shows regressions and compares strategies. It does not
  predict quality on real conversations.
- With `test-hash`, vector and cross-lingual figures say nothing about a real model.
- Answer quality, hallucinations and task success need a real model. They are not measured here.
