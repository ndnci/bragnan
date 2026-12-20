# ADR-0086: Creating images, videos, music, sounds and speech

Status: Accepted · Date: 2026-12-20

## Context
Bragnan read images and spoke, and created neither images, videos nor music. Many services do, with
very different APIs: some answer at once, others give a task to follow for minutes; some bill by the
token, others by the image, the second or the character. Several of them do nothing else and cannot
answer a message. Until now a provider was assumed to think, and its capabilities said nothing of
each model.

## Decision

### What each model is for
- Each model of a provider has uses: `chat`, `embedding`, `transcription`, `speech`, `image`, `video`,
  `music`, `sound`. They come from the provider's own list when it says so, otherwise from a catalog
  kept with the code (`crates/providers/src/media/models.json`).
- Services already supported that create, and whose official documentation says how, are asked for it
  with the key already given. Nine services that **only create** join them, in a group of their own:
  fal, Replicate, Black Forest Labs, Stability AI, ElevenLabs, Runway, Luma, Ideogram and Recraft.
- A service that only creates never answers a message: it is not a default provider, not in the lists
  of models that think, and having one is not having a model.

### Who creates what
- Each kind of creation (image, video, music, sound effects, speech) has its own ordered list of
  models, of a person or of a space, beside the lists of the four profiles. In the screen it is one
  list, **Models for**, in two groups: Thinking and Creating.
- Without a list, the first connected service that can do it is used, with the model suggested for
  that service. The screen names it.
- **The local and private profile covers creations**: nothing is sent to a service outside the
  person's infrastructure, and the screen says why nothing is available.

### Three tools
`create_image` (creates, or changes pictures of Files), `create_video` and `create_audio` (music,
sounds, speech).
- They are external and sensitive: they **ask first** by default. The question names the service, the
  model, the pictures that leave and the price when it is known.
- The cost is held on the budgets before the service is asked, then replaced by the real one.
- What is created goes to **Files** through the same path as an upload (type read from the content,
  malware scan, storage limit), with the model and the service it was made with, and is shown under
  the answer (`media.created`). Files are served in parts (HTTP `Range`), without which a video cannot
  be moved through.

### Long work, paid once
- Each call has a row (`media_jobs`) written **before** the service is asked, then the service's
  reference for the task. A worker that stops is followed by another one, which asks about the same
  task. A call that was sent and whose answer was never read is not sent again: Bragnan says that it
  does not know, instead of paying twice.
- Passing failures are tried again and the next model takes over as in ADR-0085, following the same
  two settings. A description that a service **refuses** is not sent to another one.
- Stopping the request stops following the task. What the service already made may be billed: it is
  counted.

### What it costs
A price can be per image, per second, per file or per thousand characters, besides or instead of
tokens, and usage counts those units. As before (ADR-0010), Bragnan ships no price.

## Consequences
- One key can serve both groups: an OpenAI or Gemini provider thinks and creates.
- A request can last half an hour when a video is slow, and holds its worker slot meanwhile.
- The catalog of models ages. A model that is not in it, and whose provider does not say what it is
  for, is guessed from its name; people can type any model name.
- The approval is asked for each creation. Those who create often allow the tool in Permissions; a
  request that read outside content still asks (ADR-0039).
- The adapters are tested against stand-in servers written from each official documentation. They
  were not run against the paid services.

## Alternatives considered
- **One aggregator only** (fal or OpenRouter) for everything. Simpler, but it forces an account on
  people who already pay a service that creates. Rejected.
- **A profile for creations** (economical, balanced…). What matters is which service draws well, not a
  balance between cost and reasoning. Rejected.
- **Keeping creations out of Files**, as links of the service. They expire in hours, and what is
  created would live outside the person's server. Rejected.
