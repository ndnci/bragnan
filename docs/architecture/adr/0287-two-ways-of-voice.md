# ADR-0287: What writes speech down and what reads aloud are two choices, and the first is made for everyone

- Status: Accepted
- Date: 2026-12-31
- Amends: [0031](0031-voice.md), [0083](0083-settings-of-the-instance-in-the-app.md), [0226](0226-who-speaks.md)

## Context

Voice was one choice of each person: the browser, this server or a provider did both the writing and the reading. An administrator who installed
a speech model saw nothing change, because everybody still had to choose "This server" in their own settings, and lost the voices of their
browser when they did. The screen of the administrators mixed models that write, voices that read and one that tells voices apart, without
saying what each is for. A provider could only be used with a key of the person or by each person choosing the shared one.

Three measures counted for the rest:

- a long dictation sent whole was refused after 30 seconds, and lost;
- the voice service takes about 75 MB of memory at rest; what the texts gave, 2 GB, is its ceiling;
- on two processors, Whisper base takes 8.1 s to write 44 s of speech and lost a whole sentence; Parakeet Ultra takes 3.6 s, without a mistake
  on the recordings of people we tried in English, French, German and Spanish.

## Decision

1. **Two choices.** `voice_settings` keeps apart what writes down (`mode`, `provider_id`, `stt_model`) and what reads aloud (`speak_mode`,
   `speak_provider_id`, `tts_model`, `voice`). An older app that knows one choice sends it without `speak_mode`: it is taken for both.
2. **The first one has a value for everyone**, the setting `dictation` of the instance: the device of each person (the default), this server, or
   a provider shared with everyone, with its model. `as_instance` says that a person left it to that. Who had chosen something keeps it. When
   what was decided is not there any more, the device of each person writes: nobody is left without dictation.
   It also decides for voice messages and for the notes of recordings.
3. **What a provider is paid for speech is counted**, in the usage and the budgets of who speaks, when its price is known. A spent budget
   refuses before the provider is called.
4. **Parakeet Ultra joins the catalog** and is the first choice for its 25 languages; Whisper stays for the others. With several models
   installed, the language decides. It runs in a program of its own, loaded on first use and stopped after five idle minutes, like Whisper.
5. **Pieces.** The service cuts what it writes in the silences, 24 seconds at most: memory does not grow with the length, and one piece
   that fails is one piece.
6. **Words while speaking.** A device that dictates to this server asks for the words of the piece under way, every two seconds at most, one
   request at a time, which never waits in line and never delays the real work. It stops on a server that takes more than three seconds. A provider
   is never asked, since it would be paid twice.
7. **The screens go by use**: understanding what people say, reading aloud, telling voices apart, waking. The advised model, computed from the
   processors, the memory and the language, is at the top, the others behind a button. Installing opens a window that follows the download, and
   offers at the end to use the model for everyone.
8. **A dead end has a way out.** Beside a text that says that something is off, who may turn it on goes to its screen, and anybody else asks
   the administrators (`AskAdministrators`, on the requests of [ADR-0238](0238-menus-that-hold-what-is-used.md)).

## Consequences

- One click of an administrator gives everyone a dictation that stays on the server, and nobody has to give up the voices of their browser.
- Parakeet Ultra is a download of 640 MB and takes about 1.2 GB while it works. A server with less than 2 GB free is advised Whisper.
- A server without a voice reads nothing: the device reads with one of its own that works without the network, so that what was meant to stay
  on the server is not sent to the maker of the browser.
