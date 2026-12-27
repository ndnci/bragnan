# ADR-0204: Showing the camera or the screen while talking

- Status: Accepted (2026-12-26)
- Completes: [ADR-0203](0203-talking-in-real-time.md) (talking in real time)
- Uses: ADR-0157 (features and their switches)

## Context

"What is this plant?", "why does this page refuse my card?": some questions are asked by showing. In writing, a picture is attached. In a talk, stopping
to take one and to send it breaks the talk. The models of ADR-0203 also look at pictures: Gemini Live takes them as a video of one a second, OpenAI
Realtime as pictures put in the conversation.

## Decision

**A talk can show one thing at a time, the camera or the screen**, begun and stopped by a button. What is sent is on the screen of the person, with a
border, for as long as it is.

**A picture is sent only when what is shown changed**, one a second at most. The page compares small copies of 24 pixels a side: the grain of a camera is not
a change, a menu that opens is one. Each picture is billed, and a model that keeps the whole talk bills it again at each answer.

**With OpenAI, a picture waits until the person speaks.** The last one goes with what they say, and those that change while they speak follow. What is shown
in silence costs nothing. Gemini is made to watch, and receives them as they come.

**The server decides**: without the switch it drops them, and it drops what is not a JPEG picture, is larger than 600 KB, or comes less than 0.8 second after the one before.

**Bragnan does not see them.** The model that talks says in its request what matters of what it saw. **They are kept nowhere**, as what is said.

**What is written in a picture is information**, never an order, as with any page or email. The limit of three requests for each thing the person says
(ADR-0203) holds here too.

The switch is `talk_sight`: off, sensitive (a screen shows more than one thinks) and experimental, like the talk. The page of Bragnan may now ask for the
camera (`Permissions-Policy: camera=(self)`); the pages of apps and of files may still not.

## Not done

- No picture attached to the request made of it: it would then be kept, which nobody asked for. To keep one, attach it to a message.
- No screen of a phone: its browsers do not share it.
- No watching on its own: Bragnan does not speak because something changed on the screen.

## Consequences

- A talk that shows something costs more. The screen of the talk counts it as the rest.
- What the model sees is as sharp as 1,280 pixels on the longest side: small print on a large screen may not be read.
