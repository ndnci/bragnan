# ADR-0146: A phrase wakes Bragnan, heard on the device

- Status: accepted
- Date: 2026-12-24
- Amends: ADR-0031 (voice)

## Context

Speaking to Bragnan started with a press. People with their hands busy, or away from the screen, want to call it: "Ok
Bragnan". A microphone that stays open is a matter of trust before it is one of comfort.

## Decision

- **Nothing leaves the device before the phrase.** The engine runs where the microphone is: in the browser, in a worker.
  The server keeps the phrase and its sounds (`wake_phrases`), so that the other devices of the person know it, and never
  receives a recording of it.
- **Off until chosen, device by device.** The phrase belongs to the person; listening belongs to the device and is kept
  there. The bar at the top says so on every screen, one press stops it, and the sphere watches. An administrator can turn
  the whole thing off (`wake_phrase`, Administration → Voice models).
- **The phrase is learned by saying it.** The engine knows the sounds of English and Chinese. Looked for as a dictionary
  writes it, "Ok Bragnan" is found 72 to 83 times in 100 in English and never in French or German. Looked for as the
  engine heard this person say it, it is found 83 times in 100 in English and in French, and 50 to 100 times in 100
  in the others ([measure](../../operations/evaluation.md#the-phrase-that-wakes-bragnan)).
- **It is proved before it is kept**: recognized three times in a row, then not once while something else is said. A miss is
  learned too; a line that something else sounds like is given up.
- **sherpa-onnx** (Apache-2.0) with its model `zh-en-3M`: the one engine that takes any phrase without training and runs in
  a browser, in Rust, on Android and on iOS. The WebAssembly is the one of the official package, unchanged; four lines of
  the JavaScript in front of it are (`packages/wake/scripts/build.mjs`), because it is made for Node. Every file is checked
  against its SHA-256.
- **The pages' security policy does not change.** WebAssembly needs `'wasm-unsafe-eval'`: only the worker's own file is
  served with it, and with nothing else it could reach than its files.
- **After the phrase**, two notes, then what a conversation does: a silence sends what was said, and the answer is read
  aloud. What the assistant may do does not change.
- **One tab listens** (Web Locks). It rests while somebody speaks to Bragnan or while it speaks. After a failure it tries
  again three times, later each time, then says so and waits for the person.

## Considered

- **Listening on the server.** Better models, and a microphone that sends everything all day: no.
- **The browser's own recognition.** It sends what is said to its vendor, all day.
- **A model per phrase** (openWakeWord, LiveKit WakeWord): fewer misses, but each phrase is trained for an hour on a
  graphics card. It could serve the usual phrase one day.
- **Porcupine**: an account and a key for each instance, and a licence that is not free.
- **Building the WebAssembly ourselves**, with only this in it: 12 MB instead of 16 (4.6 once compressed, kept by the
  browser), for a C++ toolchain to keep up to date.

## Consequences

- The app has to be open: a page that is closed hears nothing. **The app for computers goes on with its window closed**: the
  window is only hidden, and its page listens at full speed there (measured with WebKitGTK: the sound and the worker do not
  slow down, only the timers do). It opens hidden with the computer when the phrase was turned on, comes to the front when it
  hears it, and the icon by the clock pauses it. WebKit opens the microphone only for a page that is on a screen, and leaves
  it open afterwards: on Linux, the page of a hidden window is put on a screen that nobody sees for that moment. On macOS,
  where this could not be tried, the window has to be opened once after the app started. A second engine in Rust would be lighter in memory, for the same model to
  carry, learn and keep up to date twice.
- **The phone app listens while it is on the screen**, and never behind it: both systems keep that for calls and music. It
  runs the same engine, in a page of the instance that it opens and never shows (`/wake/phone.html`), because the JavaScript
  of the app cannot run WebAssembly. The app opens the microphone itself and gives the sound to that page, so it also works
  with an instance without HTTPS. A native engine would add about 20 MB to the app for each kind of processor, and a second
  copy of the model. The instance that serves the page is the one the phone was paired with: it hears what the web app of the
  same instance would. The engine needs the vector instructions of WebAssembly (Chrome 91, Safari 16.4): the small files around it
  are written for older pages, so that a phone too old says what to update instead of failing without a reason.
- **What a browser keeps**: the engine and its model for a year, under a folder that has their version in its name; the
  small files around them are asked for again each time, because they change with Bragnan and not with the engine.
- It uses about 4 % of one core of a laptop while it listens.
- Someone else who says the phrase wakes it too: it knows a phrase, not a voice. What is sensitive still asks.
- In languages far from English, some phrases are never recognized: the trial says so before anything is kept.
