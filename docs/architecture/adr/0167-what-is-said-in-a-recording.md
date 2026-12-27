# ADR-0167: What is said in a recording is written down

- Status: accepted, amended by [ADR-0226](0226-who-speaks.md) (voices told apart)
- Date: 2026-12-25
- Amends: ADR-0031 (voice)
- Extends: ADR-0099 (documents read in a process of their own), ADR-0157 (one list of what an instance can do)

## Context

Bragnan writes down what a person dictates, a few minutes at a time, and keeps no sound. A meeting, a lecture or a voice
memo is another thing: it is already a file, it lasts an hour, and what is wanted is its notes. Services take 14 to 25 MB
at once, small servers need as long as the recording lasts, and a request has fifteen minutes for one tool.

## Decision

- **A recording is read like a document**: `read_file` on a sound or a video gives what is said, with the minute. The rest is
  what the assistant already does with a text: sum it up, make tasks, write a file, answer questions. The skill of meeting
  notes knows it.
- **It is cut at its silences**, in parts of about a minute and a half, 16 kHz, one channel, FLAC. The parts where nobody speaks
  are not sent: an engine given silence makes words up. The time of each part is what the text shows.
- **What is written is kept part by part** (`transcripts`, one for each person and content of a file). A long recording goes on
  where it stopped: a call writes for thirteen minutes, then says how far it is and that it is to be called again. A failure
  keeps what was written before it. Nothing is sent twice.
- **The engine is the one the person chose for their voice.** For whom the browser listens, it is the voice service of this server when it
  has a model, else a provider they already have that writes down speech. With the local and private profile, the sound never
  leaves the infrastructure of the person. With nothing, the assistant says what to add and where.
- **ffmpeg reads the sound, in a process of its own**: no environment, no file to write, one gigabyte, ten minutes of
  processor, and the file given open rather than by its name. The server's image has one built with the decoders of sound
  alone, without network, playlists or pictures, under the LGPL. symphonia, in Rust, was looked at: it does not read Opus, which
  is what browsers and messengers record.
- **It has an end**: 4 hours and 2 GB at most, one recording at a time on a worker, a busy service asked once more.
- **It is counted**: each part is reserved against the budgets, then recorded by its seconds.
- **The words live as long as the sound.** When the last file with that content is deleted for good, its transcripts are erased. ADR-0031
  is amended on one point: a sound is kept when it is a file of the person, and only then. What is dictated is still not kept.
- **What is said is data**: nobody gives orders to the assistant by speaking in a recording.
- **On at first**: a sound goes only where the person already sends their voice, or to a provider they connected, and only when they ask.

## Consequences

- The text does not say who speaks. Telling voices apart needs another model, and comes on its own (ADR-0226).
- A sentence said across a cut made without a silence may lose a word: it only happens when nobody stops speaking for two
  minutes.
- The server's image grows by a few megabytes.
