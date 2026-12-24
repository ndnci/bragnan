# ADR-0145: A request never fails for its pictures, and an error of a model is said in plain words

- Status: accepted
- Date: 2026-12-24
- Amends: ADR-0076 (choosing a model per message), ADR-0141 (what is missing is said the same way)

## Context

A photo sent to an assistant whose model is DeepSeek V4 Flash at OpenRouter ended with "The model provider returned an
error: HTTP 404: {"error":{"message":"No endpoints found that support image input"…". Two things were wrong:

- whether a model reads pictures was decided for a whole kind of provider. At OpenRouter, and at every service that gives
  the models of many, it depends on the model. The person even had other models that read pictures;
- the words of the provider were shown as they came, to somebody who can do nothing with them.

A text model refused tools in the same way before ADR-0141.

## Decision

- **Reading pictures belongs to the model.** The list of models of the provider says it for OpenRouter, Anthropic, Mistral,
  Venice AI, Vercel AI Gateway, Hugging Face and others, each in its own fields: `ModelInfo::sees` is yes, no or unknown.
  The list kept with the provider is read again when it is older than a day, or was kept before this was read, once an
  hour at most and for 8 seconds at most. That call costs nothing.
- **When the model is known not to read them**, the first of the person's models that does takes the request, and the
  details of the request say so. Never against their choice: a model chosen for the message stays, and so does the local
  and private profile.
- **When none does, or when the provider refuses**, the same model answers without the pictures. In place of each one it is
  told that it did not see it, why, with the words of the provider marked as data, and which other model could. It tells the
  person in a sentence, in their language, and does what it can. A refusal is recognized by its words; one that says
  nothing clear (a wrong request, an unknown model) with pictures in it is tried once without them. What was refused is
  remembered for an hour, so that the next request does not ask for the same refusal.
- **Under the answer, a card** (`pictures.unseen`): why, a button for each model of the person that reads pictures, three at
  most and the nearest first, which asks the same again with the same files, and the words of the provider, folded.
- **When no model can answer at all** (a refused key, no credit left, a provider that is down), nobody is left to write a
  sentence: the app has one for each kind of failure, with what can be done, in every language, and the original error
  folded under it. A test compares the kinds of the server with the sentences of the apps and of the terminal.
- **Large pictures are made smaller** instead of refused: over 3.5 MB, up to 40 MB, they are drawn again at 2048 pixels at
  most. A picture that cannot be opened is said to the model by its name. Other documents (PDF, office files, text) never
  depended on this: their text is read on the server, whatever the model.

## Considered

- **Refusing the message in the composer** when the model does not read pictures: it is known only when the provider says it,
  and the words of the message often have an answer without the picture.
- **Sending the picture to another model that describes it**: a second provider would receive a private picture that the person
  gave to the first one. The button does it when they want it.
- **A list of models kept in Bragnan**: it would be wrong within a month.
