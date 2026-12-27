# Phone calls

Bragnan can call a number for you: book a table, ask for a price or opening hours, move an appointment. You say what you want, it shows you what it is
going to say, and you approve.

::: warning Experimental
It was built from the documentation of Twilio and tested with a stand-in, not yet with a real call. Try it first on your own number.
:::

## Ask for a call

> Call the restaurant Chez Paul in Lyon and book a table for four on Friday at 8 pm. 8:30 would do too.

Bragnan asks you, each time, with:

- the number, with its country, and who answers there;
- what the call is for, and what would do;
- what may be told of you besides your name, such as a number to call back;
- the language it will speak.

Change what is wrong by answering in the conversation. Nothing is dialed before you approve.

Then it calls. The voice says first that it is an AI assistant, that it calls for you, and that it writes down what is said. It says what it calls for, listens,
repeats the day and the time, and says goodbye. You read what came of it, and what was said, in the answer.

## What it does not do

- **It agrees to nothing else.** If they offer another day, it says that you will call back.
- **It knows nothing more of you** than what you approved, and can look nothing up during the call.
- **It never calls an emergency service.** Call them yourself.
- **It does not call by itself.** An automation that needs a call waits for your yes.
- **Nobody can call it back** on that number: it is not answered by Bragnan.

A call lasts 10 minutes at most, and you can have 10 a day. **Stop** under your request ends the call at once.

## Before you use it

Some countries have rules on automated calls and on writing down what somebody says on the telephone. The first sentence says both, which is what most of them
ask for. Call people who expect it or businesses, at the hours when one calls them. It is not made for advertising, and the conditions of Twilio forbid what the law forbids.

## For an administrator

1. **A number of Twilio that can call**, in **Administration → Chat apps and phones → SMS**: the account of the [text messages](../operations/chat-apps.md). A messaging service
   (`MG…`) cannot call.
2. **The countries** that may be called, in the console of Twilio, under the geographic permissions for voice. Open only those you need.
3. **A key of OpenAI or Google Gemini**, that of the instance or of each person: the same as to [talk in real time](talk.md).
4. **Phone calls** in **Administration → Features** (`BRAGNAN_FEATURE_PHONE_CALLS`).

The instance has to be reachable from the internet with `https`: Twilio brings the sound there. Twilio bills the instance for each minute, which the usage of people
does not show; what the model that speaks costs is in their usage and their budgets.

The sound goes through Twilio and through the service of the model. Bragnan keeps no sound: only what was said, in writing, in the request.
