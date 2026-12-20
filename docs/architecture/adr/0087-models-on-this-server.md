# ADR-0087: Models that run on this server, chosen in Administration

Status: Accepted · Date: 2026-12-20

## Context
Bragnan could use an Ollama or another server that somebody had already set up, and nothing more:
no list of models, no download, no word on whether the machine could run them. Creating images or
videos (ADR-0086) always needed an outside service, so the private profile had nothing to create
with. Most people connect a hosted model and never need any of this: it must cost them nothing.

## Decision

### LocalAI, as an optional part, absent by default
- The engine is [LocalAI](https://localai.io) (MIT): one server for text, images read, searching by
  meaning, speech both ways, images, videos, music and sounds, over the OpenAI protocol that Bragnan
  already speaks. Ollama does text only; running one engine per kind would mean as many services to
  update and protect.
- It is the part `models` of the install, like the antivirus and the voice service. **Nothing of it is
  downloaded unless somebody asks**: at installation (the question answers no by default) or with the
  **Install** button of Administration, through the manager (ADR-0063) or the platform the instance runs
  on (ADR-0064). **Uninstall** stops it; the models are kept or, when the administrator ticks it, deleted
  (`--delete-models`).
- Its image is pinned by digest. With an NVIDIA card that containers can use, the installer picks the
  variant of the image made for it.

### What it may do
- Only the API and the worker reach it, on the internal network, with a token of its own. It has a way
  out, unlike the voice service, because it downloads models and their engines by itself.
- Everything of LocalAI that is not running models is **turned off**: its chats and agents, add-ons,
  connectors, command execution, collections, MCP, peer-to-peer and metrics.
- The assistant has no tool that installs, removes or sets a model: it is an administrator's click.

### The catalog
- `crates/local-models/catalog.json` is made by `scripts/local-models.py` from the model index of the
  pinned LocalAI version: every entry that does something Bragnan can use, with the size of its files
  read from where they are published, its license and its page. LocalAI is told to read the same
  version of the index, so an entry of the catalog always installs what it describes, and it checks
  the SHA-256 of each file that the index gives. LocalAI may prefer another build of the same model
  for the machine, often a larger one: the request names the entry itself, so what is downloaded is what
  was shown and assessed.
- It is the whole index, not a selection: the screen searches and filters. Licenses that forbid
  commercial use are marked, and so are models published without their safety training.
- A model that is not in it can be added by its address on Hugging Face.

### Whether this server can run it
- The memory a model needs is worked out from the size of its files. It is compared with the graphics
  memory, then with the memory the service may use; the disk and the processor count too.
- Three faces, each with its reasons in figures: **runs well**, **runs, slowly or tightly**, **cannot
  run here**. For the last one the download is disabled and says why. The server works it out again and
  refuses, whatever the screen sent.

### Downloads
- A request is a row of `local_model_installs` until its model is installed: waiting, downloading with
  its progress, or failed with the reason and **Try again**. One download at a time, started and
  followed by the worker, and by the API when somebody looks at the screen; a lock keeps them from
  doing it twice. LocalAI forgets its downloads when it restarts: the row starts it again, at most
  five times, and it goes on from what it had received.
- What is installed is never copied to the database: LocalAI is asked each time.
- A model in use (a profile, a kind of creation, a voice, somebody's choice) is not deleted at the first
  click: the screen says where it is used and how many people it concerns, and asks again. Those people
  go on with their next model. The one memory search reads with is never deleted: another one must be
  chosen there first, or nothing could be found any more.

### Using them
- Once a model is installed, a shared provider **This server** appears, kept up to date by Bragnan:
  nobody edits or deletes it, and an administrator only chooses which of its models answers by default.
  Once the part is uninstalled, the provider is put aside rather than deleted: what people had chosen
  is found again if it comes back. It is local, so the private profile can use it, for thinking and for
  creating. It never becomes the default by itself.
- Advanced settings, explained and bounded, each with the recommended value: per model, the size of
  its context, the layers on the graphics card, the processor threads and the requests at once; for
  the service, how many models stay loaded, how long an idle one stays and how much memory may be
  used. They are LocalAI's own settings and are kept by it.
- Many entries of the index ask for the longest context their model knows, up to 128,000 tokens: more
  memory than the model itself. Once a model is installed, this is left to LocalAI, which fits it to the
  machine, until an administrator sets another size.
- LocalAI keeps a copy of every image, video and sound it creates. Bragnan saves them in the person's
  own files, so the copies go to a temporary folder and are erased after an hour.

### Development
- ADR-0037 stands: in development and demo modes, the address of the service is refused outside the
  dev VM, as the sandbox's is. Tests (test mode) point it at a small stand-in server that follows the
  same API: no model is ever downloaded or run by the tests or by the CI.

## Consequences
- An install that does not ask for it has nothing more to download, run or update.
- The catalog follows the LocalAI version: updating one means running the script again.
- The size of a model says what it needs in memory, not how good or how fast it is: the faces are an
  estimate, and the screen says so.

## Alternatives rejected
- **Ollama as the engine**: simpler, but no images, videos, music or speech.
- **Installed by default**: hundreds of megabytes and a service to run for the many who will not use it.
- **LocalAI's own interface**: another sign-in, other words, and settings that Bragnan's rules on
  sharing and privacy do not see.
