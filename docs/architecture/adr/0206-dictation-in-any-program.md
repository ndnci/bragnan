# ADR-0206: Dictation in any program

- Status: Accepted (2026-12-26)
- Completes: [ADR-0143](0143-a-desktop-app-that-opens-the-instance.md) (the desktop app), ADR-0031 (dictation)
- Uses: ADR-0147 (how the app types)

## Context

Dictation exists in the message box of Bragnan. People write most of their day elsewhere: an email, a form, an editor. The desktop app already has a
shortcut that works everywhere, a paired session with the instance, and a way to type on Windows and on Linux with X11.

## Decision

**A shortcut to dictate, none until the person chooses one**, among the options of the computer. Held, it listens until it is let go; pressed for less than 0.6 seconds, it
listens until it is pressed again. It ends by itself after 5 minutes.

**A band says that it listens**, with how loud it hears and how long it has listened, and two buttons. It never takes the keyboard, so the program that had it keeps
it. It is a page of the app with commands of its own: the page of an instance gains nothing (ADR-0143). It opens the microphone when the keys are pressed and
closes it when they end it; it says “Speak now” only once the microphone is open.

**The voice service of the person writes it**, on the instance opened last, by the route that the message box uses. Nothing is written on the computer, and neither the app nor the
instance keeps the sound. Silence is not sent: a service that is given silence invents words. Whoever leaves dictation to their browser is told to choose a service, with a button.

**The words are typed where the cursor is, on one line.** An end of line could send a message or start a command before anybody read it. The app waits until the keys of
the shortcut are let go, which would change what is typed.

**Where no program may type for another, the band shows the words with a button to copy them**: on Wayland, and on macOS, which forgets that permission at each update of an app
that is not signed (ADR-0147). The clipboard is never written without that button: it may hold something the person needs.

**A second shortcut asks about what is selected**, on Windows and on Linux with X11. The app reads the selection when the keys are pressed and only then, and opens the instance with it
quoted in the message box, under what was being written. Nothing is sent before the person sends it.

**No switch of the instance.** It is chosen on each computer, it asks the instance for nothing that the message box could not ask, and a role without the right to ask cannot use it.

## Not done

- Typing on Wayland. The portal for remote control could do it, with a permission that some desktops ask at each start; to look at again.
- Correcting or rewriting what was said with a model: it would cost more, take longer, and change words that nobody reads again.
- Words that appear while one speaks: the services that write a voice are given a whole recording.

## Consequences

- Three keys can be taken in all programs. Each list has its own, so one choice never takes the keys of another.
- `POST /api/v1/voice/transcribe` is asked by devices of the kind `desktop` as well.
