# ADR-0226: Voices told apart in a recording and in a call

- Status: Accepted (2026-12-27)
- Amends: [ADR-0167](0167-what-is-said-in-a-recording.md) and [ADR-0222](0222-calls-joined.md) (the text did not say who speaks), [ADR-0031](0031-voice.md) (a third kind of model in the voice
  service)
- Uses: ADR-0039 (outside content), ADR-0127 (nothing without an end)

## Context

The notes of a meeting are worth more when they say who took what on. The text of a recording gave the words and the minute, and nothing of who speaks. Some providers tell voices apart, each in its own
way and most of them not at all; and a print of somebody's voice is something to keep on one's own server, for as short a time as possible.

## Decision

**The voice service of this server does it**, for every recording and every call joined, whoever writes the words down. It is a model of the catalog of voices, with its files pinned and checked like the
others: installed, it is used; removed, it is not. It is not installed at first. There is no other switch.

**Two small models, one library.** pyannote segmentation 3.0 (MIT) hears where a voice begins and ends, WeSpeaker CAM++ (CC BY 4.0, trained on VoxCeleb) makes a print of each voice, and sherpa-onnx (Apache-2.0) runs both on the processor. They
run in a program of its own, started for each part and gone after it: the memory is given back, and a part that never ends is stopped after three minutes.

**A voice keeps its number.** A recording is written down in parts of about a minute and a half, so each part knows nothing of the others. The service gives a print with each voice, and the server compares
it with those it has already heard in that recording: close enough, it is the same voice; otherwise it is a new one. Whoever said only a few words in a part is given the nearest voice, because a short print is a poor
one. Voices are numbered in the order in which they begin to speak.

**A print lives as long as the work.** It is kept beside the words (`voices` of `transcripts` and of `attended_calls`), because a recording can be written down in several goes, and it is erased with the last part or when the
call ends. Nobody is known again from one recording to another, and there is no list of voices.

**Nobody is named.** The text says "Voice 1", "Voice 2", and only when there are at least two. The assistant is told to use a name when what is said makes it certain or when the person gives it, and never to guess one.

**The words come with their voice**: with a model of this server, whisper gives the moment of each few words, and each goes to the voice heard then. A provider mostly gives no moments: the part is cut where another
voice begins, and each piece is sent by itself. That makes more requests, for the same seconds.

**The words come first.** When voices cannot be told apart, because the service does not answer or the model fails, the part is written down without them.

## What was measured

Four meetings of the AMI corpus (public, in English), 106 minutes in all, each heard twice: by the headsets, mixed into one sound, and by one microphone on the table. Of the time when one person speaks and is
heard, the share given to the right one, and how many voices were found:

| Meeting | Length | People | Headsets | Microphone on the table |
| --- | --- | --- | --- | --- |
| ES2004a | 17 min | 4 | 98 %, 4 voices | 94 %, 7 voices |
| IS1009a | 14 min | 4 | 97 %, 4 voices | 95 %, 5 voices |
| TS3003a | 25 min | 4 | 98 %, 4 voices | 92 %, 4 voices |
| EN2002c | 50 min | 3 | 96 %, 8 voices | 95 %, 9 voices |

2 to 12 % of the speech is not heard as such, and is not counted. The words were not looked at, only the voices. The limits were chosen on these same meetings, so another recording can do worse: how close two prints of one voice are
(0.55), how long somebody speaks in a part before they are a new voice (7 seconds, 4 in the first part), and how readily a part is cut into voices (0.6).

In a long meeting, one person can end with several numbers. Softer limits (0.45 and 0.5) give fewer numbers, 3 to 6 for these same meetings, but took two people for one in two of
the four: a number too many is seen by whoever reads, two people under one number are not.

3D-Speaker CAM++, trained on Chinese and English, was measured too. It did as well with the headsets and less well with the microphone on the table, and a small change of its limits made two people one.

On two threads of a laptop's processor of 2020 (Core i7-10870H), it takes five to six minutes for an hour of meeting, while the laptop did other work.

## Not done

- Two people who speak at the same time: the words go to one of them.
- What was written down before stays without voices: it would have to be paid for again.
- "Measure" is not offered for this model: how long it takes depends on how many people speak.
- Other languages were not measured. A print is of a voice, not of words, but meetings in one language prove nothing of the others.

## Consequences

- It is wrong at times: a voice taken for another, or one person with two numbers. The guide says so, and the assistant is told.
- The image of the voice service grows by the library, about 35 MB.
- With a provider, a lively conversation makes many short requests. One of less than a second is not sent.
