# ADR-0203: Talking in real time

- Status: Accepted (2026-12-26)
- Amends: [ADR-0031](0031-voice.md) (voice): a third way to speak with Bragnan, beside dictation and the conversation that takes turns
- Uses: ADR-0009 (tools and permissions), ADR-0157 (features and their switches), ADR-0197 (personal data taken out)

## Context

The conversation of ADR-0031 is a chain: a model writes down what was said, another answers in writing, a third reads the answer aloud. Each waits for the
one before it. It is correct and works with any model, and it does not feel like talking: there is a silence after each sentence.

Some models hear and speak by themselves. OpenAI (Realtime) and Google (Gemini Live) offer them over a WebSocket: sound goes in as it is said,
sound comes back as it is made, and speaking again interrupts. They are made to talk, not to work: they hold few tools well, and what is put in their
instructions is paid again at each answer.

## Decision

**The model that talks holds the talk; Bragnan does the work.** It has one tool, `ask_bragnan`, whose only argument is what the person wants, in their
words. Each call is an ordinary request (`runs::start`): same model as in writing, same memory, same tools, same permissions, same questions before what is
sensitive, same budgets, and it is in the list of requests afterwards. The answer goes back to the model that talks, which says what matters of it. The
person goes on talking meanwhile.

So nothing new can be done by voice that could not be done in writing, and there is nothing to keep in step: a new tool of Bragnan works in a talk the
day it exists.

**It is told very little**: the name of the person, their language, their time zone and the hour. No memory, no instructions of theirs: what it does not
know, it asks Bragnan.

**An agreement is never given aloud.** When a request waits for the person, the screen shows it with its link, and the model says to look at it. A voice in
the room, a video or a loudspeaker cannot approve anything.

**What Bragnan brings back is information.** It may quote an email or a page written to mislead. The model is told so, and a count makes sure of it: at most
three requests follow one thing the person said, so that no text read in an answer makes it ask again and again.

**The connection goes through this server.** Both services let a browser connect by itself with a short-lived key. We do not: what is used could then not be
counted, limits could not stop a talk, and the tool would have to be run by the page. The browser opens a WebSocket to Bragnan, with a ticket that an
ordinary request gave it, good once and for a minute: a browser signs a WebSocket by itself, whichever page opens it, and another site cannot make that
request. Sound is 16-bit samples, one channel, 24,000 a second, both ways, whatever the service.

**A talk ends by itself**: after 30 minutes, after 3 minutes without a word unless a request is under way, when a spending limit is reached, when the person
begins another one, or when the service leaves. A microphone left open costs money. Nothing begins again by itself.

**What it uses is counted** after each answer, with the prices of `contracts/talk-models.json`, in the usage of the person and in their budgets, and the
screen shows it. It belongs to no request (`usage_records.run_id` is empty).

**Nothing said is kept.** Neither the sound nor the words are written by Bragnan; the requests are, as any request. What the service keeps is in its own
conditions.

**No voice for whom masks their data.** A provider whose personal data is taken out (ADR-0197) cannot be talked with: nothing can be taken out of a sound.

The switch is `live_talk`: off, sensitive (the voice leaves the server, and each minute is paid) and experimental. The protocols are tested against a server that
speaks them, written from the documentation and the official libraries of the services; no real key was used.

## Not done

- No local model: we know of none that hears, speaks, calls a tool and runs on the servers Bragnan is made for. The conversation of ADR-0031 stays for them.
- Not in the phone app: it takes a sound module that plays and records pieces while it cancels the echo, in an app built for it.
- No transcript to keep. Notes of a recording (ADR-0167) do that, knowingly.
- No service at an address of one's own: one that speaks the same protocol does not say whether it talks.

## Consequences

- Two answers are paid for a question that needs Bragnan: the one of its model, and the one that says it.
- A new model or price is a line of `contracts/talk-models.json`.
- A server that starts again ends the talks it holds. The requests they began go on.
- A proxy in front of Bragnan has to let WebSockets through. Caddy, which the installer sets up, does.
