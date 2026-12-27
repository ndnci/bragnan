# ADR-0205: Phone calls

- Status: Accepted (2026-12-26)
- Uses: [ADR-0203](0203-talking-in-real-time.md) (models that hear and speak), ADR-0103 (the Twilio account of the text messages), ADR-0009 and ADR-0097
  (tools and approvals), ADR-0039 (outside content), ADR-0157 (switches)

## Context

Restaurants, doctors, garages and town halls often answer only the telephone. Bragnan finds the number and the hours, then leaves the call to the person. A
model that hears and speaks can hold a short call, and Twilio, which an instance may already use for its text messages, can place one and hand its
sound to a server.

A call is not an email. Somebody answers who asked for nothing, in real time, and what is agreed cannot be read again before it is sent.

## Decision

**One tool, `call_by_phone`, that asks each time**, in every mode, with the number, who answers there, what the call is for, what may be told of the
person, and the language. No setting, rule or earlier approval answers for them (`Stake::Person`).

**The voice says first that it is an AI, for whom it calls, and that what is said is written down.** If they do not want to speak with it, it thanks them and
ends the call.

**The model of the call has nothing of Bragnan**: no memory, no file, no tool but two, to end the call and to press keys. Whoever answers is a stranger
who may try to have it say or do something else: it can only say what the person approved. It is told to agree to nothing that is not written there.

**What was said is outside content.** It comes back to the request between marks, as data; from then on what leaves the instance asks first (ADR-0039).

**Two processes hold a call.** The worker places it and waits for its end; the API server receives the sound (`GET /api/v1/calls/{id}`, a WebSocket) and holds
it with the model. They share a row of `phone_calls`. Twilio brings no proof of who it is on a WebSocket that its documentation describes, so the call is
placed with a word of 64 characters, kept as a hash, which opens it once, while it rings.

**It ends by itself**: after 10 minutes, which Twilio is told too; after 45 seconds without a word; when a spending limit is reached; when the request is
stopped. **It is not placed twice**: a call of the tool that is made again after a crash waits for the call that it placed. One at a time and 10 a day for a person.

**What is kept**: the words of the call are in the step of the request, as any result, and erased from the row once read. No sound is kept.

**Numbers are whole**, with their country, from 8 to 15 digits: the short ones, emergency services among them, cannot be written. Which countries may be called is
chosen at Twilio.

The switch is `phone_calls`: off, sensitive and experimental. It takes a Twilio number that can call, and a service of ADR-0203. The sound and the two sides of a
call are tested with a stand-in that speaks as Twilio documents; no real call was placed.

## Not done

- **Nobody calls Bragnan.** The number a call comes from can be forged, so answering its person takes a code and a link between a number and an
  account. It is another decision.
- No call without a person: an automation can ask for one, and it waits for their yes.
- What Twilio bills is not in the usage of the person: it says the price some time after the call. It is on the account of the instance.
- No transfer of the call to the person, who can call back.

## Consequences

- The laws on automated calls and on writing down a talk differ from one country to another. The guide says so; the first sentence of the call is what most
  of them ask for.
- The address of the instance has to be reachable from outside with `https`, as for the text messages.
