# ADR-0141: What is missing is said the same way, whatever the tool and the model

- Status: accepted
- Date: 2026-12-24
- Amends: ADR-0111 (the assistant knows Bragnan)

## Context

`about_bragnan` answers when it is asked (ADR-0111). Three cases were left:

- **The model did not ask.** The instructions named five features that were off. An email account nobody connected, a
  voice service that is not there or a role that does not allow the browser were found out by failing, or not at all.
- **The model cannot ask.** One without tools had a single sentence, that it cannot act. Asked for an automation, it
  answered that Bragnan has none.
- **A tool failed because something is not there.** Each had its own sentence. Some said to ask for the feature, others
  named a menu, one of which no longer exists, and the model stopped there.

## Decision

- **One kind of failure, `ToolError::Missing`**: what is not there (a feature, a science kit, an account of the person)
  and why it matters now. The way to have it is written in one place, `crates/agent/src/missing.rs`. The person reads
  why, with the step; the model reads why and what to do.
- **The instructions say what is not there, and only that**, from the table of `about_bragnan`: what is off or not set
  up, what the person has not connected, with its link, and what their role does not allow. An instance where all is
  there has not a word more. This changes when a setting changes, so the provider's cache keeps it.
- **Only what changes an answer is in the instructions.** That no email account, antivirus or local model is set up for
  the server is told by `about_bragnan` and Health: no request fails for it.
- **A model without tools is given the whole table in short**: what there is, with links, and what there is not. It says
  that another model can do it, instead of that Bragnan cannot. It costs about 1,500 tokens, only for these models.
- **Which model has no tools is told by the model.** A kind of provider says what its interface takes, not what each
  model behind it can do: Ollama, OpenRouter, vLLM and llama.cpp refuse the whole call, and the request failed. That
  refusal is now recognized by its words, kept for an hour, and the request is taken up again without tools by the
  same model: whoever chose a small model of their own does not want another one to read them instead. A model that
  refuses again ends the request; nothing is tried more than three times.
- **A private request without memory** still says nothing of what the person has or has not connected.
- **Health** checks the web search, the memory search and the chat apps too. Only the search service an administrator
  runs is asked whether it answers: a search in the others is counted, and sometimes paid.

## Considered

- **The whole table for every model.** Paid for at each request, when a tool gives the same on demand (ADR-0111).
- **Asking for the missing thing from the server's own code**, at the first failure. Whether a request needs it, or can
  do without, is for the model to judge; and a card nobody needs teaches people to close cards.
- **Asking each provider which of its models take tools.** Only some say so, each in its own way, and a server started
  without the right option refuses them for a model that has them. The refusal is right in every case.
- **Hiding the tools of what is not connected.** The model would then know neither that it exists nor how to have it.
