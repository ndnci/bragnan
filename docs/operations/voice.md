# Voice

Each person chooses, in **My Bragnan → Voice**, how the assistant hears and speaks to them. Design:
ADR-0031.

- **Your browser** (the default): the browser's own speech recognition and voices. Free and
  nothing to set up, but the browser may send audio to its vendor. A window says so the first
  time you dictate, with "Use this server's voice" beside it, and the settings always do.
- **This server**: the voice service described here. Audio stays on your machine.
- **A model provider**: one of the person's providers that can transcribe or speak (OpenAI, an
  OpenAI-compatible server, Gemini, Mistral). The provider bills it, and voice use is not
  counted in budgets. A voice or a transcription model that OpenAI stops is replaced by
  the one it recommends, without anything to change.

The microphone of the message field works in two ways. **Click it** and it listens until you click **Finish**, however
long you pause (five minutes at most with this server or a provider). **Hold it** and it listens while you hold. In
conversation mode, where nobody presses anything, a pause ends what you say.

With this server or a provider, a long dictation is sent in pieces of about half a minute, cut where you pause: its words appear while you still
speak. A piece that fails is sent again by itself, in parts of about ten seconds. If the server still does not answer, your recording is kept with **Try again**: on your device, so you can close Bragnan and come back. It is
deleted once its words are there, when you delete it or sign out, and after a week. It is not kept on a device when an administrator turned off
**Opening without a connection**: it then stays in the page only.

When the microphone does not open, or nothing is understood, a message above the message field says so, with **Start again**. With the voice service, **Dictate with Bragnan** is beside it: this server listens until the page is closed.

**Nothing is recorded on an iPhone or iPad?** With **Your browser**, Safari and the app added to the home screen use the speech
recognition of the device:

- turn on **Dictation** in **Settings → General → Keyboard**;
- allow the microphone and the speech recognition when the device asks. The app added to the home screen may ask again;
- if it still fails, choose **This server** or a provider in **My Bragnan → Voice**: the device then only records.

**Since iOS 27**, that recognition has a fault: it understands the first dictation, then stops answering until the browser or the app is closed
([WebKit bug 321436](https://bugs.webkit.org/show_bug.cgi?id=321436)). With the [voice service](#the-voice-service) installed, Bragnan does not use it on
these iPhones and iPads: this server listens, without anything to choose. Without it, close Bragnan completely and open it again, or use the
microphone of the keyboard.

## Talking in real time

A model that hears and speaks by itself can hold the conversation, with no wait between sentences: see [Talk in real time](../guide/talk.md) for what
people see. Off by default, in **Administration → Features** (`BRAGNAN_FEATURE_LIVE_TALK`).

- It takes a key of OpenAI or Google Gemini, of the instance or of the person. The key stays on the server, which holds the connection with the service.
- The browser opens a WebSocket at `/api/v1/voice/talks/…`. A proxy of your own in front of Bragnan has to let it through and leave it open for half an hour:
  with nginx, `proxy_http_version 1.1`, the `Upgrade` and `Connection` headers, and a longer `proxy_read_timeout`. Caddy needs nothing.
- Its cost is in the usage of each person, and their budgets stop it.

## A phrase that wakes Bragnan

In **My Bragnan → Voice → Wake Bragnan by voice**, each person can choose a phrase, "Ok Bragnan" for example. While the app
is open on a device that listens for it:

1. say the phrase, and wait for the two notes;
2. say what you want: a silence sends it;
3. the answer is read aloud, and the device listens for the phrase again.

Choosing it takes a minute: you say it a few times, it proves that it recognizes it, then you say something else and it
proves that nothing else wakes it. A phrase of several clear syllables works best. The engine knows the sounds of English
best; in some languages a phrase may never be recognized, and the trial says so.

- **What is heard stays on the device.** The engine runs in the browser. The server keeps the phrase and the sounds it is
  made of, for your other devices, and never a recording. After the phrase, what you say goes where the choice above says.
- **Each device has its own switch**, off at first. The ear in the bar at the top says whether the microphone is open; it also
  stops it.
- **One tab listens**, and only while the app is open. [The app for computers](../guide/desktop.md) listens with its window closed
  too, as long as it stays by the clock: the menu of its icon pauses it. The phone app listens while it is on the screen: turn it on in
  its **Settings**, and pause it from the home screen. In a phone's browser, it stops when the browser goes to the background.
- **It knows a phrase, not a voice**: somebody else can say it. Actions that ask first still do.
- An administrator can turn it off for everyone in **Administration → Voice models** (`BRAGNAN_WAKE_PHRASE=off`).

If it wakes too often or not enough, change **How easily it wakes**, or choose a longer phrase.

## The voice service

The voice service is optional. Without it, the "This server" choice is simply not offered.

## What the service is

`bragnan-voice` is one container:
- whisper.cpp turns speech into text;
- Piper reads text aloud;
- sherpa-onnx tells apart the voices of a recording;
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
| Voices told apart | 34 MB | ~300 MB while it works | Saying who speaks in the notes of a recording or a call |

After installing a model, press **Measure**. It reports the seconds of work per second of
speech, without loading time:
- below 1 keeps up with speaking;
- well above 1 means the browser or a provider will feel faster.

A small VPS can handle short messages but not a fluent conversation.

The model that tells voices apart is not measured: its time depends on how many people speak. On two cores of a laptop of 2020, a meeting
of an hour takes it five to six minutes, besides the writing. It is used for [the notes of a recording](../guide/recordings.md) and for
[those of a call](../guide/calls.md), as soon as it is installed; remove it to stop. The voices are told apart on this server, even for people whose
words are written down by a provider: Bragnan then sends one piece of sound for each turn, which makes more requests for the same
number of seconds. Design: ADR-0226.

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
