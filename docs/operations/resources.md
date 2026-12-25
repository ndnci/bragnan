# Resource use

What an instance uses, measured with `make measure` on the production setup: the installer's
`compose.yml` with its four services (PostgreSQL, the API, the worker and the web app). The
numbers below come from one run on the machine described at the end. They will differ on yours:
run the same measurement there to know.

## In short

- **Memory:** about **150 MiB** for the four containers at rest on a fresh instance, about
  **310 MiB** after sustained load, most of it PostgreSQL's cache. The Compose file allows up to
  1 GB for the API, 2 GB for the worker and 512 MB for the web app; a server with **2 GB** of
  memory, the installer's minimum, leaves room for the system and the database to grow.
- **CPU:** close to nothing at rest. Under heavy API load, PostgreSQL does most of the work.
- **Disk:** about **970 MB** of images to download, and a database of **80 MB** after the
  measurement's data. Files you upload come on top, in the objects volume.
- **Start:** **12.5 s** from all services stopped to ready.

A language model is not part of these numbers: hosted models run elsewhere, and a local model
(Ollama) needs its own memory, from a few GB upwards. The optional services are not measured
here either: the code sandbox and its browser, the voice service, local embeddings and the models
that run on the server (see [Code sandbox](sandbox.md), [Voice](voice.md),
[Local embeddings](local-embeddings.md) and [Models that run on this server](local-models.md)).

## Measurements

CPU is in percent of one processor thread, as `docker stats` reports it: 100 % is one thread
fully used. Memory is what `docker stats` reports for each container.

| Phase | Container | Memory, mean | Memory, max | CPU, mean | CPU, max |
| --- | --- | --- | --- | --- | --- |
| At rest | postgres | 59 MiB | 108 MiB | 9.3 % | 237.3 % |
| At rest | api | 27 MiB | 36 MiB | 1.7 % | 44.8 % |
| At rest | worker | 5 MiB | 7 MiB | 0.3 % | 0.5 % |
| At rest | web | 61 MiB | 64 MiB | 1.6 % | 16.0 % |
| At rest | **all four** | **153 MiB** | 214 MiB | | |
| API load | postgres | 126 MiB | 147 MiB | 483.1 % | 710.5 % |
| API load | api | 44 MiB | 45 MiB | 43.1 % | 91.0 % |
| API load | worker | 5 MiB | 8 MiB | 0.4 % | 7.6 % |
| API load | web | 75 MiB | 99 MiB | 18.3 % | 50.0 % |
| API load | **all four** | **249 MiB** | 298 MiB | | |
| Run load | postgres | 182 MiB | 187 MiB | 28.0 % | 40.4 % |
| Run load | api | 45 MiB | 46 MiB | 4.6 % | 7.6 % |
| Run load | worker | 11 MiB | 12 MiB | 11.6 % | 16.4 % |
| Run load | web | 75 MiB | 77 MiB | 7.7 % | 30.4 % |
| Run load | **all four** | **312 MiB** | 321 MiB | | |
| At rest after load | postgres | 191 MiB | 193 MiB | 1.2 % | 5.4 % |
| At rest after load | api | 43 MiB | 44 MiB | 0.2 % | 2.6 % |
| At rest after load | worker | 10 MiB | 11 MiB | 0.3 % | 1.3 % |
| At rest after load | web | 67 MiB | 69 MiB | 0.7 % | 15.6 % |
| At rest after load | **all four** | **311 MiB** | 317 MiB | | |

The maxima at rest are short spikes in a few samples; the means are what an idle instance
uses.

**API load:** 16 clients sending requests back to back for 60 s, through the web app's
address as a browser would. Mostly reads, some writes and memory searches, on an account with
300 tasks and 300 memories at the start. About 160 requests a second in all, none failed.

| Request | Count | Errors | Per second | p50 | p95 | p99 |
| --- | --- | --- | --- | --- | --- | --- |
| GET /me | 1871 | 0 | 31.2 | 61.5 ms | 177.5 ms | 252.4 ms |
| GET /tasks | 2352 | 0 | 39.2 | 142.1 ms | 255.8 ms | 349 ms |
| POST /tasks | 975 | 0 | 16.3 | 123.7 ms | 244.3 ms | 335.8 ms |
| GET /memory/items | 1534 | 0 | 25.6 | 48.3 ms | 149 ms | 227.5 ms |
| POST /memory/search | 1485 | 0 | 24.8 | 82.5 ms | 193.6 ms | 293 ms |
| GET /runs/recent | 947 | 0 | 15.8 | 45.5 ms | 150.8 ms | 250.7 ms |
| GET /stats | 435 | 0 | 7.3 | 81 ms | 209.3 ms | 331.4 ms |

`GET /tasks` answers with 200 tasks (its default page; the account had about 1,300 by the end),
the largest answer of the mix.

**Run load:** 4 clients each sending a request to the assistant as soon as the previous one was
answered, for 60 s. A person can have at most 5 requests running at once. Runs used the offline
model of the demo mode, which answers at once: the time below is Bragnan's own part of a request
(queueing, context and memory, events, the answer saved), measured from sending to the finished
run. A real model's time comes on top.

| Request | Count | Errors | Per second | p50 | p95 | p99 |
| --- | --- | --- | --- | --- | --- | --- |
| run (request to answer) | 369 | 0 | 6.2 | 621.1 ms | 802.7 ms | 991 ms |

**Disk**

| What | Size |
| --- | --- |
| Image of the API and the worker | 246 MB |
| Image of the web app | 283 MB |
| Image of PostgreSQL with pgvector (`pgvector/pgvector:0.8.7-pg17`) | 442 MB |
| Database volume after the measurement | 80 MB |

**Machine:** measured on 2026-12-10 at commit `9697fd8`, Intel Core i7-10870H (16 threads),
31 GB of memory, Linux 7.0, Docker 28.3. The images were built locally with
`make docker-build` (amd64).

## How it is measured

`make measure` ([`scripts/measure-resources.sh`](../../scripts/measure-resources.sh)) needs the images of `make docker-build` and
Node. It installs an instance with the installer under a project name of its own, measures, and
removes it:

1. Start time: all services stopped, then started, until the web app answers and the API
   reports healthy.
2. An administrator, an API token and the offline model, then the seed data.
3. 30 s to settle, then 60 s **at rest**.
4. 60 s of **API load**, then 60 s of **run load** ([`scripts/measure/load.mjs`](../../scripts/measure/load.mjs), Node's `fetch`
   only).
5. 30 s to settle, then 60 s **at rest after load**.

`docker stats` samples each container every two seconds or so throughout. Two settings differ
from a production instance, for the measurement only: the demo mode, so that runs use the
offline model (no provider, no network, no cost), and no API rate limit, since all the load
comes from one address (by default, `BRAGNAN_API_RATE_LIMIT` allows 1,200 requests a minute per
address).

The amount of load and data can be changed: `API_USERS`, `RUN_USERS`, `LOAD_SECONDS`,
`IDLE_SECONDS`, `SEED_TASKS` and `SEED_MEMORIES`. `REPORT=FILE` writes the report to a file.
Other images: `SERVER_IMAGE`, `WEB_IMAGE` and `TAG`.
