# ADR-0031: Voice

Status: Accepted, amended by [ADR-0203](0203-talking-in-real-time.md) (talking in real time) and [ADR-0226](0226-who-speaks.md) (voices told apart) · Date: 2026-12-10

## Context
The specification asks for a natural voice mode:
- push to talk, with continuous conversation as an opt-in;
- streaming where possible, interrupting the assistant by speaking (barge-in), a mute or stop
  button, and the text always available;
- a female voice by default when there is one, other voices, language, voice and rate
  preferences, and a way to try them.

It names three ways to get there:
- the browser's or device's own speech, free, with a warning that recognition may go to a remote
  service;
- a private mode on the instance (whisper.cpp or equivalent, Piper or similar voices), where no
  audio reaches an outside service, with no invisible model download and with versions, hashes
  and licences checked;
- optional paid providers, opted into, with their prices.

The same requirements also cover:
- the hardware: indicators of how fit the machine is (CPU, memory, architecture, GPU, disk,
  languages), an optional quick benchmark, costs and an explicit fallback, without promising
  fluent local speech on a small VPS;
- resources: lazy loading, unloading when idle, and limits on resources and concurrency;
- privacy: revocable microphone permissions, and audio not kept by default.

## Decision

### Three modes, chosen per person
`voice_settings` holds each person's choice (owner-only RLS):

| Field | Meaning |
| --- | --- |
| `mode` | `system`, `local` or `provider` |
| `provider_id`, `stt_model`, `tts_model` | The provider and its models, in provider mode |
| `voice` | The voice |
| `rate` | Speaking rate, 0.5 to 2 |
| `speak_replies` | Read answers aloud |
| `conversation` | Listen again after reading; needs `speak_replies` |

Nothing is set until the person chooses, and the default is `system`.

- **System**: the browser's Web Speech recognition and `speechSynthesis`. The server sees only
  the text. The settings and the composer say plainly that the browser may send audio to its
  vendor. The default voice is a female voice of the language when the browser has one, found by
  name, since browsers do not say.
- **Local**: the instance's voice service. Audio goes from the browser to the API and from there
  to the service, and nowhere else.
- **Provider**: one of the person's model providers that can transcribe or speak (OpenAI,
  OpenAI-compatible, Gemini and Mistral for transcription). It is chosen on purpose, and the
  settings say the provider bills each recording and answer. Voice calls are not counted in
  budgets: providers bill audio by duration, a unit the budgets (tokens and money per model call)
  do not have yet.

The API is the same for both server modes:
- `POST /api/v1/voice/transcribe` takes the raw recording (`audio/webm`, `ogg`, `wav`, `mpeg`
  or `mp4`, at most 20 MB);
- `POST /api/v1/voice/speak` returns the audio, `Cache-Control: no-store`.

In system mode both answer 409, because the browser does the work.

### The voice service
`services/voice` is a small Node server with no dependencies. It is built into its own image
(`deploy/docker/voice.Dockerfile`) and holds:
- **whisper.cpp v1.8.2**, built from its checksummed source. The build includes every CPU variant
  of the architecture, and the best one is picked at start.
- **Piper 2023.11.14-2**, from its checksummed release.
- **ffmpeg**, which turns any recording into 16 kHz mono before whisper reads it.

The service runs:
- as a non-root user, read-only, without capabilities;
- with its models on a volume;
- on the internal network only (compose profile `voice`). It has no route out, so audio cannot
  leave it, whatever it runs.

Only the server reaches it, with a shared token of at least 32 characters
(`BRAGNAN_VOICE_URL`, `BRAGNAN_VOICE_TOKEN`).

How it uses resources:
- **Lazy loading and idle unloading.** The speech-to-text model is loaded on first use, as a
  whisper.cpp server on the service's loopback, and unloaded after `VOICE_IDLE_SECONDS`
  (300 by default). Piper starts for each piece of speech; a voice loads in well under a second.
- **Concurrency.** One request at a time by default (`VOICE_MAX_JOBS`), eight waiting at most;
  beyond that it answers 429.
- **Limits.** Recordings of up to ten minutes, 4,000 characters of text at once, and time limits
  on each step. Compose caps the memory (2 GB) and the CPUs (2) by default.
- **Privacy.** Audio and text go through a private temporary directory, removed straight after.
  Nothing is logged but failures, without their content.

### Models: a pinned catalog, installed only on request
`services/voice/catalog.json` lists the models. The service and the server read the same file.
- **Speech to text:** whisper tiny, base and small (multilingual, MIT).
- **Voices:** Piper voices for the languages of the interface that have some, a female one and a
  male one where both exist (the list is in `docs/operations/voice.md`), all under licences that
  allow any use:
  - public domain, CC0, CC BY 4.0, Apache-2.0, or the M-AILABS licence;
  - voices whose data is non-commercial (CC BY-NC) or AGPL are left out;
  - a voice is added only after the pinned Piper has spoken with it: the voices trained again in
    2026 use sounds written with two characters, which Piper 2023.11.14-2 refuses to load, so the
    catalog keeps the revisions made before.

Every file has:
- an address pinned to a repository revision (a commit hash, not a branch);
- its size and its SHA-256.

Nothing is downloaded until an administrator presses Install, and the confirmation shows the
size, the host and the licence. Then:
1. The worker runs the `voice.install` job, three attempts at most.
2. It downloads each file over HTTPS through the egress guard (public addresses only). The file
   hosts redirect to their CDN, so each redirect is followed and checked again, five at most.
3. It streams the file to the service.
4. The service writes it beside its final name, checks the size and the SHA-256 as it arrives,
   and renames it only when both match.

A model counts as installed once all its files are there. A failed download says why in the
settings. Removing a model deletes its files, and unloads it first if it is loaded.

The service itself has no internet access; the server downloads for it. This keeps the
property that audio cannot leave the service, and all downloads go through the egress guard.

### Fit for the machine, honestly
The service reports:
- the architecture, the cores, the memory (its cgroup limit when lower than the machine's), the
  free disk;
- whether a GPU is present. This build does not use one, and the settings say so.

Each model gets a rating:
- **suited**;
- **limited**: memory under twice its need, or fewer cores than it wants;
- **not recommended**: memory under its need, disk too small, or, for speech to text, half the
  cores or fewer.

The settings show each reason in words. They also say that a small server can transcribe short
messages but not keep up with a fluent conversation. An administrator can **measure** an
installed model: seconds of work per second of speech, with loading left out. Below 1 keeps up.
The Health center has an optional *voice* check that reports:
- off;
- unreachable;
- a model or a voice missing;
- an installed model rated not recommended.

In every case the fallback is explicit: the person picks the browser or a provider.

### In the app
- **Push to talk.** The microphone button records:
  - in system mode, with Web Speech. It gives no level, so on desktop Chromium browsers the
    microphone is also opened beside it, only to draw the waves; elsewhere a second capture can
    silence the recognition, and the waves stay flat;
  - in the server modes, with `MediaRecorder` (Opus in WebM or Ogg, or MP4).
- **When recording stops.** It stops when asked, after a 1.5 s pause once speech was heard, after
  8 s with nothing heard, or after two minutes. The microphone is released right after, so the
  browser's indicator goes off.
- **The transcript.** It goes into the composer to be read over. In a conversation it is sent at
  once.
- **Reading answers aloud.** Finished answers of requests sent from the composer are read aloud
  when the person asked for it:
  - without Markdown, links or code blocks;
  - in pieces of about 280 characters cut at sentence ends. In the server modes the next piece is
    fetched while one plays. This is the streaming available today: whisper.cpp and Piper answer
    per piece, not per word.
- **Stop and barge-in.** A stop button sits by the microphone while reading. Pressing the
  microphone, typing or starting a new request stops the reading at once. The text stays on
  screen throughout.
- **Continuous conversation.** It is opt-in and needs `speak_replies`. When reading ends, the
  microphone opens again, and saying nothing ends it.
- **Trying the voice.** "Save and try" reads a sample sentence with the saved settings.

## Consequences
- Private voice costs the operator an image of about 800 MB and, when used, up to 1.2 GB of
  memory for whisper small. Tiny and base fit a 2 GB machine. Nothing is downloaded or loaded
  until someone asks.
- Speech-to-text streaming word by word, and voices beyond the catalog (Kokoro, other languages),
  are not offered. Adding a voice is a catalog change, with its revision, hash and licence
  checked.
- The browser mode stays the free default and does not promise privacy.
- Voice use through a provider is not counted in budgets yet (see above).
- The mobile app (MO-001) will reuse the same API and settings.
