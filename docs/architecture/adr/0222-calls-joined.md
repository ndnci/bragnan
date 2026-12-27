# ADR-0222: The assistant joins a video call

- Status: Accepted (2026-12-26), amended by [ADR-0226](0226-who-speaks.md) (voices told apart)
- Uses: [ADR-0153](0153-choose-the-browser.md) (the browser with a window), [ADR-0167](0167-what-is-said-in-a-recording.md) (what writes down speech), ADR-0039 (outside content), ADR-0097
  (approvals), ADR-0127 (nothing without an end), ADR-0157 (switches)

## Context

Bragnan writes down a recording and makes its notes. For a video call, somebody has to record it first, which guests often cannot do. The services have ways in for programs, but each
one its own, with an account of a developer, a review, or a paid plan. All of them let a guest in by the link, in a browser.

## Decision

**A guest, in the browser of the sandbox.** The browser with a window opens the link, writes its name, asks to join and waits to be let in, as somebody would. The rules of each service are
patterns on the words, the buttons and the fields of its English pages (`services/browser/src/calls.mjs`). It has no microphone and no camera, refuses every permission, and
clicks only on what the rules name. When a service asks for an account or refuses, the call is not joined: nothing is tried to get around it.

**It says what it is.** The name of the guest says that it is an AI and for whom it takes notes; the first thing it does inside is to write it in the chat. The person cannot change either: they
see both when they approve.

**The person approves each call**, in every mode (`Stake::Person`): it brings a machine that writes among people who did not ask for it. An automation can ask for one, and it waits for their yes.

**No sound is kept.** What the browser plays goes to a sound card that exists only in its container. A program there cuts it at the silences, in parts of 45 to 75 seconds, held in memory until the
worker has their words. The worker gives each part to what the person uses for speech, counted and limited as any use of a model, writes the words down and asks for the next one: a part is
given again until its words are kept, so that a worker that restarts loses nothing.

**A job looks at the call and comes back**, every few seconds while it waits, every 20 seconds once inside. No worker is held for the length of a call. The row of `attended_calls` says where it is;
the link, the password and the greeting are erased when the call ends, the words when they are in the file.

**It ends**: when the call does; when the person says so; after 20 minutes at the door, 15 minutes of silence or 3 hours; when a spending limit is reached; after three failures in a row of the engine or
of the browser. The browser is opened once: a call that is lost is not joined again by itself.

**The words are data.** They become a Markdown file in the person's files, and a request in the same conversation reads it to make the notes, as it reads any attached file. What people
say in a call gives no orders.

**The sound takes the way of every page.** The browser sends no UDP outside of the proxy, so the sound comes by the relays of the services, over TCP and the port 443. The proxy checks each address, as it
does for a page.

The switch is `join_calls`: off, sensitive and experimental.

## Not done

- **Nobody is named.** One sound comes out of the browser. The pages show who speaks, each in its own way, and that would be one more thing that breaks. Since ADR-0226, voices are told apart by their sound, without a name.
- It does not speak, nor answer in the chat.
- No pictures: neither what is shared on the screen nor the faces are looked at.
- No bot of the services themselves (Zoom Meeting SDK, Teams bots, Meet Media API): each takes an account, a review or a plan, for one service.

## Consequences

- The pages change. A page the rules do not know leaves the guest at the door until it gives up, and the first words of that page are shown to the person.
- The laws on writing down what people say differ. The guide says that everybody has to agree; the name and the greeting are not an agreement.
- A call takes about 1 GB of memory of the server for as long as it lasts.
