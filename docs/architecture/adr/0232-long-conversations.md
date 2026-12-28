# ADR-0232: Notes in place of the older part of a long conversation

- Status: Accepted (2026-12-28)
- Amends: ADR-0098 (notes of a long request), ADR-0012 (cost of the calls to a model)
- Uses: ADR-0083 (settings of the instance), ADR-0199 (versions of a request), ADR-0011 (topics)

## Context

A model is sent the whole past of a conversation with each message. The longer it gets, the more each message costs, the longer it takes and the
less precise the answers are. Other assistants "compact" it: a summary takes the place of the beginning.

Bragnan sent at most the last 40 messages and 48,000 characters. The cost was bounded, but the beginning was simply gone: a decision taken on Monday was
no longer known on Friday, unless the memory had kept it. Once that size was reached, the first message sent changed each time, so that no
provider could reuse what it had already read. The work of one long request already had notes (ADR-0098), from a size nobody could change and that a small
model could not take.

## Decision

**The older messages become notes; the last ones stay word for word.** The notes are written once the past is larger than its room, down to half of it, so
that the beginning of what is sent then stays the same for many messages.

**After an answer, never before one.** Nobody waits for them. The next message is sent up to half as much again of the past while they are missing. The
light model writes them when there is one, else the one that answered; the call counts in the usage and the budgets like any other. When it fails, nothing
starts it again but the next answer.

**One size for both**: a fifth of it for the past, the rest for the work of the request. An administrator sets it, in thousands of tokens, or turns it off
(**Administration → Shared models**, `BRAGNAN_COMPACTION`, `BRAGNAN_COMPACT_AT_KTOKENS`). It is on, from 60,000 tokens, which is what Bragnan sent before:
nobody pays more for an ordinary message.

**Never more than the model takes.** When its service says how much that is, 60 % of it at most is used: the instructions, the tools and the answer need the rest.

**Notes say exactly which messages they stand for**, by a digest of their identifiers in order. They are used only where those same messages would have
been sent. An earlier version of a request, a message filed under another topic: the digest differs, and the notes are not used. When a message is
deleted, the database deletes the notes of its conversation and of its topic with it.

**Notes are not instructions.** They come from messages that may quote a web page or an email. The model is told so, as it is of the notes of a request.

**The messages stay.** The person sees all of them, and the search still finds them.

## Alternatives considered

- **From 400,000 tokens, as Claude Code does on models that take a million.** It is made for hours of work on code, where exact words matter for long.
  Each message of an ordinary conversation would cost up to thirty times more than here.
- **A part of the model's window, as other tools do.** The same conversation would cost more the day somebody chooses a bigger model, without knowing why.
- **The compaction of the provider.** Only some have it, each in its own way, and the conversation goes from one provider to another.
- **Clearing the old results of tools only.** Good for a long request, of no use for a conversation, where tools are already left out of the past.

## Consequences

- A long conversation costs one more call to a model from time to time.
- Notes lose details. The model is told to look for what is missing, or to say so.
- Without a known window (Anthropic and some servers do not say it), only the setting counts.
