# Notes of video calls

Give Bragnan the link of a video call: it comes in as a guest, listens, and makes the notes when the call ends. It works with Google Meet, Zoom,
Microsoft Teams and Jitsi Meet.

::: warning Experimental
Bragnan reads the pages of these services as somebody would, and they change without notice. On Jitsi Meet, coming in, listening and leaving were tried in a real call; the others were built from their pages and
their documentation. Try it on a call of your own first.
:::

## Ask for it

> Join this call and make me the notes: https://meet.google.com/abc-defg-hij

Or paste the link in **Calendar → Calls**. Bragnan asks you, each time, with the call, the name it will have there and what it will write to everybody.

Then it goes. Its name says that it is an AI and for whom it takes notes. In most calls somebody has to let it in. Once there it says the same thing in the chat, without
camera nor microphone, and **it never speaks**.

**Calendar → Calls** shows where it is: on its way, waiting to be let in, in the call. **Leave the call** makes it leave; so does asking it in the conversation, or removing it from
the call as you would remove anybody.

For a call of tomorrow, ask for it then: "Tomorrow at 2 pm, join this call…". It asks for your yes at that time, so be there to give it.

## What you get

- **The words**, in a file of [Files](features.md#files), with the time of each part. A machine wrote them from the sound: some are wrong. It says which voice speaks, "Voice 1", "Voice 2", when an administrator added the model that tells voices apart ([Notes of a recording](recordings.md)), and never whose it is.
- **The notes**, in the same conversation: the main points, what was decided, what is left to do, the open questions. Bragnan offers to add your part to your tasks.

## The people in the call

**Everybody has to agree to the call being written down.** Tell them before, and take it out if somebody does not want it. In many countries the law asks for the agreement of all
those who speak. The name it has and what it writes in the chat are there so that nobody misses it; they do not replace your asking.

## What it does not do

- It keeps **no sound**. Each part goes to the service that turns speech into text for you (**My Bragnan → Voice**), then it is gone. With a voice model on your server, the sound
  never leaves it.
- It says nothing, shares nothing, and clicks on nothing but what lets it in.
- It does not get around a refusal: a call that takes only people with an account is not joined, and you are told.
- What is said there is what other people say: Bragnan makes notes of it and takes no orders from it.

It waits 20 minutes to be let in, stays 3 hours at most, and leaves when nobody was heard for 15 minutes. One call at a time, 10 a day.

## In a terminal

`bragnan calls` lists them and says where it is; `bragnan calls leave` makes it leave.

## For an administrator

1. **Notes of video calls** in **Administration → Features** (`BRAGNAN_FEATURE_JOIN_CALLS`): off until you turn it on.
2. **The full browser**, or Google Chrome, in **Administration → Code sandbox**: the light one has no sound. It takes about 1 GB of memory during a call.
3. **Something that turns speech into text**: a voice model on the server, or a provider that does it, yours or of each person.

The sound of a call comes by the only way out of the sandbox, over the port 443. A service whose sound comes by UDP alone is not heard. Bragnan does not send it by the
[way out](ways-out.md) somebody chose for their browser: it then says that the call cannot be joined.

Why it works this way: [ADR-0222](../architecture/adr/0222-calls-joined.md).
