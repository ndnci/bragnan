# Instructions of a topic

Bragnan is one assistant, but it does not have to answer the same way everywhere. A topic can have its own instructions: "answer in
English", "prices without tax", "never search the web here".

## Write them

- **From a conversation**: say it. "In this topic, always answer in short sentences." Bragnan shows you the text it wants to write,
  and waits for your answer.
- **From the message box**: when it says which topic your message goes on with, press **Instructions** on that label.
- **From Memory, Topics**: open a topic, then **Write them**.
- **In a terminal**: `bragnan instructions "Trip to Lisbon" --text "Answer in English."`

## What you can set

| | |
|---|---|
| What Bragnan follows here | Up to 4,000 characters, in your own words |
| Model that answers | For this topic only. A model you choose for a message still wins |
| Files to refer to | Up to 10. Bragnan reads them when a request is about them |
| What it does without | Tools it does not use here, even when they are allowed elsewhere |

What you ask in a message always comes first. Nothing here gives Bragnan more than it has: what asks you first still does.

If the model you chose can no longer be used, your usual model answers, and the topic says so.

## In a shared space

The owners and administrators of a space write its instructions in **My Bragnan, People**, on the card of the space. The Bragnan of
each member follows them in the groups tied to that space, and when a message is sent with that space open. They say how to answer.
They never make it send, buy or delete anything, and the wishes of each member come first. Every member can read them.

In a terminal: `bragnan instructions Sales --space`.
