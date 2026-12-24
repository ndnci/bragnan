# Models that run on this server

Bragnan can download models and run them on your own hardware: text, code, reading images, searching
by meaning, speech, images, videos, music and sounds. What people write, show or say to them never
leaves the server, and nothing is billed. Design:
[ADR-0087](../architecture/adr/0087-models-on-this-server.md).

**Nothing of this is installed unless you ask for it.** Most people do well with a
[model provider](../guide/models.md) and need none of it.

The models run in [LocalAI](https://localai.io) (MIT), an optional part of the install beside
Bragnan, like the voice service. Already have Ollama, vLLM or another server of your own? Connect it
as a provider instead: it does not need this part.

## What it needs

| For | Memory | Disk |
|---|---|---|
| The part itself, before any model | a few hundred MB | about 1.5 GB; several more with an NVIDIA card |
| A small text model (1 to 4 billion parameters) | 4 GB | 1 to 3 GB |
| A capable text model (7 to 14 billion) | 8 to 16 GB | 5 to 10 GB |
| Large models, images, videos | a graphics card with 8 GB or more | 5 to 60 GB |

These are orders of magnitude: the catalog gives the size of each model and says whether **this**
server can run it. Without a graphics card, text models answer slowly and images take minutes.

## Install it

- **During the installation**: the installer asks, and *no* is the default answer. `--local-models`
  says yes without the question, `--no-local-models` skips it.
- **Later, in the app**: **Administration → Local models → Install**, or the **Server** tab. This needs
  the [manager](manager.md), or a connected [platform](platforms.md) (Coolify, Dokploy).
- **Later, by hand**, in Bragnan's folder: `./install.sh component add models`.

With Docker Compose and no installer:

1. Create a token shared by the server and the service:

   ```sh
   openssl rand -hex 32 > secrets/models.token
   sudo chown 10001:10001 secrets/models.token && chmod 600 secrets/models.token
   ```

2. In `.env`:

   ```sh
   BRAGNAN_LOCAL_MODELS_URL=http://models:8080
   BRAGNAN_LOCAL_MODELS_TOKEN_FILE=/run/secrets/bragnan/models.token
   # The most memory the models may take; leave some for the database and the rest.
   BRAGNAN_LOCAL_MODELS_MEMORY=12g
   ```

3. `docker compose --profile models up -d`, which also restarts the API and the worker with the new
   settings.

### With a graphics card

With an **NVIDIA** card, the installer picks the image made for it when containers can use the card.
That needs NVIDIA's
[container toolkit](https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/install-guide.html);
if it is missing, the installer says so, and running `./install.sh component add models` again once
it is there switches to the card. By hand, set `BRAGNAN_LOCAL_MODELS_IMAGE` to one of LocalAI's NVIDIA
images and `BRAGNAN_LOCAL_MODELS_RUNTIME=nvidia`.

Cards of other makers are not set up by the installer. An image of your own in
`BRAGNAN_LOCAL_MODELS_IMAGE` is kept as it is.

## Choose and download models

**Administration → Local models** has three views:

- **On this server**: the models you have, those on their way, which one answers by default.
- **Catalog**: over 1,900 models to search and filter by what they do.
- **Memory**: how the models share the memory of the server.

Beside each model, a face says what to expect here, with the figures on hover:

| | |
|---|---|
| Green | Runs well |
| Orange | Runs, slowly or with little memory to spare |
| Red | Cannot run: **Download** is off and says what is missing |

It is an estimate, made from the size of the model, the memory, the graphics card, the processor and
the free disk. The server checks it again when you click, and refuses a model it cannot hold.

Models are downloaded one at a time, and a download goes on when you leave the page. It can be
cancelled; one that failed says why and can be tried again, from what it had already received.

Licenses are those of the publishers. A model marked **Not for business** forbids commercial use, and one
marked **Unfiltered** was published without the training that makes a model refuse harmful requests:
think about who uses your server.

A model that is not in the catalog can be added by its address on Hugging Face. Nobody checked it, and
whether the server can run it is only known once it is there.

## Use them

As soon as one model is installed, everyone on the instance has a provider named **This server** in
their lists. An administrator chooses which of its models answers by default. It is never put in the
place of the provider people already use: they choose it in **My Bragnan → Models**.

It is on your own infrastructure, so the **local and private** profile can use it, for answers and for
creating images, videos, music and sounds.

For the voice of the assistant, and for searching memory by meaning, choose a model provider, then
**This server**, in the Voice and Memory search screens. The [voice service](voice.md) and [local embeddings](local-embeddings.md)
do the same two jobs with much less, if you need nothing else.

## Settings

Each one is explained on the screen, with its recommended value.

| For each model | Empty means |
|---|---|
| Size of the context, in tokens | what fits this server |
| Layers on the graphics card | as many as fit |
| Processor threads | one per core |
| Requests at once | what suits the graphics card, one without |

| For all of them | Recommended |
|---|---|
| Models in memory at once | 1 |
| Minutes before an unused model leaves the memory | 15 |
| Most memory they may fill | 90% |

`BRAGNAN_LOCAL_MODELS_MEMORY` is the limit of the container itself. The installer writes three quarters
of the server's memory; change it in **Administration → Server**, **Memory of each service**, or with
`./install.sh memory models 12288` (in MB). Without the installer, change it in `.env`, then run
`docker compose up -d`.

## Remove a model, or the whole part

**Remove** frees the disk. If the model is used (a profile, a list of models that create, a voice,
somebody's choice), the screen says where and asks again; people then go on with their next model. The
model memory search reads with cannot be removed before another one is chosen there.

**Uninstall** (or `./install.sh component remove models`) stops the part and keeps the models, ready if
it comes back. Tick **Delete the downloaded models too** (or add `--delete-models`) to free the disk.

[Backups](install.md#backups) do not hold the models: they are downloaded again.

## What it may reach

- Only the API and the worker talk to it, on the internal network, with a token of its own.
- It has a way out to the internet, to download the models you choose and the engines they need. It
  receives the requests people send to its models and sends them nowhere.
- Its own web pages, agents, add-ons, connectors, command execution and metrics are turned off.
- The assistant cannot install, remove or set a model: only an administrator does.

## Health

The Health center's **Local models** check says whether the part answers, whether a download failed,
whether a model no longer fits the server, and whether none is installed yet.

## Troubleshooting

- **"The part that runs models does not answer yet"**: it takes a minute or two to start. After that,
  read `docker compose logs models`.
- **A download fails at once**: the server needs to reach `huggingface.co` and `github.com`, and the
  registries LocalAI's engines come from.
- **The first answer is slow**: the model is being loaded in memory. It stays there while it is used; a
  longer time before it leaves, in **Memory**, avoids loading it again after a pause.
- **The server runs out of memory**: give the models less in **Administration → Server**, keep one model in memory at
  once, or choose a smaller model.
