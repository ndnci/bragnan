# ADR-0215: A skill from a demonstration

- Status: Accepted (2026-12-26)
- Uses: [ADR-0019](0019-skills.md) (skills), [ADR-0204](0204-showing-while-talking.md) (showing the screen), [ADR-0157](0157-what-is-on-or-off.md) (what is on or off)
- Completes: [ADR-0095](0095-learning-loop.md) (what is learned)

## Context

A skill is written by the person, or by the assistant after a request. Both start from words. Yet people often do not know how to explain what they do every
week, while showing it takes them three minutes.

The parts exist: a page can share a window, voice is written down, a message takes ten files, a model reads pictures, and `save_skill` writes a skill that
waits for a review when it comes from outside content.

## Decision

**The demonstration is recorded in the page, and becomes an ordinary message.** Nothing new runs on the server and nothing new is stored: the
model, the budget, the files, the review and the deletion are those of any request.

**Pictures, not a film.** The page compares small copies of 96 pixels a side, once a second, and keeps a picture when something changed and is still
again. A pointer that moves is not a change; a line that is written is one. At the end, the twenty pictures that best cover the whole time are left. They go
two on a sheet, each with its number and its time, which makes the ten files of a message.

**The person sees everything before it leaves.** They take out pictures, correct the words, and say what changes from one time to the next. Then they read the
message and send it themselves. Until then only the voice left the page, if they wanted it written down.

**The voice goes by pieces of twenty seconds**, each written down with the voice settings of the person. A piece in which nobody spoke is not sent:
models invent words for a silence. The browser's own recognition is not used, because it stops when its page is behind another window.

**A worker keeps the time.** A browser slows the clock of a page that is behind another window, and the person works in another window all along.

**The assistant asks before it writes.** The message tells it to say what it understood, to ask what is not clear, to write steps that hold next time, and
to say which ones it can do itself.

**Off, sensitive and experimental**: a window shows more than one thinks, and how well a model learns from pictures depends on the model.

## Not done

- **Playing the clicks back.** They break when a page changes, and would act without what the assistant checks before acting.
- **Clicks and keys read by the browser extension.** They would say more exactly what was pressed, and would also read what is typed, passwords included.
- **On a phone**: its browsers do not share the screen.

## Consequences

- The store of the web app can prepare a message with files, not only with words.
- A demonstration costs as much as a message with ten pictures.
