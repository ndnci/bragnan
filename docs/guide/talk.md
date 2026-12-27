# Talk in real time

Speak with Bragnan as on the telephone: it answers at once, and stops as soon as you speak again.

::: warning Experimental
It was built from the documentation of the two services and tested with stand-ins, not yet with a real account. An administrator turns it on in
**Administration → Features**.
:::

## What it takes

- **A key of OpenAI or of Google Gemini**, yours or that of the instance, in **My Bragnan → Models**. Other services, and models on your own server, have
  no model that talks this way.
- **A browser with a microphone**, at an `https` address. The phone app does not have it; the browser of a phone does.

## Talk

1. Open the **+** menu of your message, **Talk in real time**.
2. Press **Start talking**, and let the browser use the microphone.
3. Speak. What you say and what is answered is written on the screen too.
4. Press **End**, or close the window.

Ask for anything you would write: "what is on my calendar tomorrow?", "find me a train to Lyon on Friday", "remind me to call Paul". The model that
talks gives it to Bragnan as an ordinary request, which you see on the screen with its state, and says the answer when it comes. You can go on talking
meanwhile.

**When something needs your agreement**, such as sending an email, Bragnan asks on the screen, as always. A voice cannot agree for you.

## Show something

When an administrator turned on **Showing the camera or the screen while talking**, the talk has two more buttons:

- **Show my camera**: a plant, a label, a part that is broken. On a phone, **Other camera** goes from one to the other.
- **Show my screen**: a form, an error, a table. Your browser asks which window or tab. Choose one window rather than the whole screen: what else is on it is
  seen too.

What you show stays in view during the talk, with a border. The service receives a picture when it changes, one a second at most, and bills it. Bragnan
keeps none of them.

## Choose the voice

**My Bragnan → Voice → Talking in real time**: the service, its model and its voice. Left alone, Bragnan takes the first service that can, with its less
expensive model.

## What it costs, and when it stops

The service bills the sound it hears and the sound it makes: talking costs more than writing. The screen shows what the talk has cost so far, and it counts
in [your budgets](models.md). What Bragnan is asked to do costs what it would in writing, and is counted with that request.

A talk ends by itself after 30 minutes, after 3 minutes of silence, or when a spending limit is reached. You hold one at a time: beginning another one, on any
device, ends the first.

## What leaves your server, and what is kept

- **Your voice goes to the service** that holds the talk, with your name, your language and your time zone. It knows nothing else of you: the rest, it asks
  Bragnan for, and receives the answer.
- **Bragnan keeps neither the sound nor the words.** The requests made during the talk are in your list, and you delete them as any other.
- **A provider whose personal data you take out** cannot be used: nothing can be taken out of a voice.

To speak without any of this, keep [dictation and reading aloud](../operations/voice.md), which also work with voices on your own server.
