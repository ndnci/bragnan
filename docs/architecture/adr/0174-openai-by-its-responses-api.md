# ADR-0174: With a key of OpenAI, requests go through its Responses API

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0070 (the ChatGPT plan, which already used it), ADR-0170 (how much a request thinks)

## Context

Bragnan spoke to OpenAI through Chat Completions, as to every compatible server. OpenAI keeps it, but no longer for everything
(developers.openai.com/api/docs/guides, read on 2026-12-25):

- "Starting with GPT-5.4, Chat Completions does not support tool calling with `reasoning_effort` values other than `none`."
- "GPT-6 Astra and GPT-6.1 Sol require the Responses API for tool calling", and so does GPT-6.1 Terra.

An assistant calls tools in nearly every request: with a key, these models could not be used.

## Decision

- **OpenAI itself, with a key, is asked through `POST /v1/responses`.** The rule is its address (`openai.com`). Every other service, and
  an address of somebody else given to this kind, keeps Chat Completions. An old model that OpenAI says has only the older API is
  asked there.
- **Nothing is kept at OpenAI**: `store: false`, and the whole history each time, as with a ChatGPT plan. One module writes the
  requests and reads the answers of both.
- **What a model thought before it called a tool goes back with the call**, as OpenAI asks. It is sealed: Bragnan cannot read it. It is kept
  with the call, like the thought signatures of Gemini, with a mark that says who made it, and is never sent to another service.
- **Tools keep their schema** (`strict: false`): left out, OpenAI rewrites it, and the model must fill in every optional argument.
- **Quick and Deep work** for the models whose page says what they take. A name that is not in the list is not guessed.
- **Small calls** (a title, a topic) ask those models for the least they allow.

## What was not checked

There was no key of OpenAI to try it with. The format is the one the ChatGPT plan already uses, the differences come
from the documentation, and tests compare what is sent and read with it.
