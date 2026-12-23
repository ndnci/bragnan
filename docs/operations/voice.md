# Voice

Each person chooses, in **My Bragnan → Voice**, how the assistant hears and speaks to them. Design:
ADR-0031.

- **Your browser** (the default): the browser's own speech recognition and voices. Free and
  nothing to set up, but the browser may send audio to its vendor. A window says so the first
  time you dictate, with "Use this server's voice" beside it, and the settings always do.
- **This server**: the voice service described here. Audio stays on your machine.
- **A model provider**: one of the person's providers that can transcribe or speak (OpenAI, an
  OpenAI-compatible server, Gemini, Mistral). The provider bills it, and voice use is not
  counted in budgets.

The microphone of the message field works in two ways. **Click it** and it listens until you click **Finish**, however
long you pause (five minutes at most with this server or a provider). **Hold it** and it listens while you hold. In
conversation mode, where nobody presses anything, a pause ends what you say.

The voice service is optional. Without it, the "This server" choice is simply not offered.

## What the service is

`bragnan-voice` is one container:
- whisper.cpp turns speech into text;
- Piper reads text aloud;
- ffmpeg converts recordings;
- a small server answers the Bragnan API.

It runs:
- as a non-root user, read-only, without capabilities;
- on the internal network only, with no route to the internet. Model files are downloaded by
  Bragnan's worker and handed to it.

Resources:
- The speech-to-text model loads on first use and is unloaded after five idle minutes.
- One request runs at a time and up to eight wait; beyond that, people are asked to try again.
- Recordings are dropped as soon as they are answered; nothing is logged but failures.

With the installer or on Coolify and Dokploy, turn it on in **Administration → Server**.

## Turn it on (Docker Compose)

1. Create a token shared by the server and the service:

   ```sh
   openssl rand -hex 32 > secrets/voice.token
   sudo chown 10001:10001 secrets/voice.token && chmod 600 secrets/voice.token
   ```

   The service runs as uid 10001, like the API and the worker.

2. In `.env`:

   ```sh
   BRAGNAN_VOICE_URL=http://voice:8096
   BRAGNAN_VOICE_TOKEN_FILE=/run/secrets/bragnan/voice.token
   ```

3. Start it with its profile, then restart the API and the worker so they read the new settings:

   ```sh
   docker compose --profile voice up -d
   ```

4. In **Administration → Voice models**, an administrator installs a speech-to-text
   model and at least one voice. Nothing is downloaded before that.

The image is `ghcr.io/OWNER/bragnan-voice` (amd64 and arm64), or build it yourself:

```sh
docker build -f deploy/docker/voice.Dockerfile -t bragnan-voice .
```

## Choosing models for your machine

The settings show the server's cores, memory (the container's limit when lower) and free disk.
Each model gets a rating:

- **Suited**: it fits comfortably.
- **Limited**: memory is tight or there are fewer cores than it likes, so expect it to be slow
  under load.
- **Not recommended**: not enough memory or disk, or far too few cores for speech to text.

Rough guide:

| Model | Download | Memory in use | Good for |
| --- | --- | --- | --- |
| Whisper tiny | 74 MB | ~400 MB | Short messages on a small VPS (1–2 cores); makes mistakes |
| Whisper base | 141 MB | ~600 MB | Everyday dictation on 2–4 cores |
| Whisper small | 465 MB | ~1.2 GB | Better accuracy; 4 cores or more |
| A Piper voice | 20–60 MB | ~150–300 MB | Reading answers; fast even on small machines |

After installing a model, press **Measure**. It reports the seconds of work per second of
speech, without loading time:
- below 1 keeps up with speaking;
- well above 1 means the browser or a provider will feel faster.

A small VPS can handle short messages but not a fluent conversation.

A GPU, if present, is reported but not used: this build runs on the processor.

Compose limits the service to 2 GB of memory and 2 CPUs. Change these with
`BRAGNAN_VOICE_MEMORY` and `BRAGNAN_VOICE_CPUS`, and run more requests at once with
`BRAGNAN_VOICE_MAX_JOBS` if you have the cores.

## Where models come from

[`services/voice/catalog.json`](../../services/voice/catalog.json) lists every model:
- its files, pinned to a repository revision (a commit hash);
- each file's size and SHA-256;
- its licence.

| Languages | Voices |
|---|---|
| English, French, German, Spanish, Italian, Dutch, Swedish, Ukrainian | a female one and a male one |
| Portuguese, Danish, Norwegian, Finnish, Turkish, Russian | a male one |
| Chinese, Japanese, Korean, Arabic, Hindi, Azerbaijani, Armenian, Georgian | none yet |

All are under licences that allow any use. The languages without a voice have none that meets this
condition and that the service can speak; for them, use the voice of the browser or a provider's.
Understanding speech works in every language: the Whisper models are multilingual.

When an administrator presses Install:
1. The worker downloads each file over HTTPS through the egress guard. The worker needs internet
   access, as it already does for model providers.
2. It sends the file to the service.
3. The service keeps it only if the size and checksum match.

A failed download shows its reason in the settings and can be tried again. **Remove** deletes
the files. Installing and removing are recorded in the audit log.

## Health

The Health center's optional **Voice service** check says one of:
- off;
- unreachable (check the container and `BRAGNAN_VOICE_URL`);
- missing a model or a voice;
- an installed model is not recommended for this machine;
- fine.

The service also answers `GET /healthz` without a token, which the image's health check uses.

## Troubleshooting

- **"The instance's voice service is not reachable"**: the container is down, the URL is wrong,
  or the token differs. The API logs "the voice service refused the token" in that last case.
- **"No speech-to-text model is installed"** or **"No voice is installed"**: install one in the
  settings.
- **Very slow answers**: measure the model. Pick a smaller one, give the container more CPUs, or
  suggest the browser mode.
- **"The voice service is busy"**: too many people speaking at once for `BRAGNAN_VOICE_MAX_JOBS`.
