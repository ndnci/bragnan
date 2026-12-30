# Models and costs

## Providers

| Kind | What it is |
|---|---|
| They make their own models | OpenAI, Anthropic, Gemini, Mistral, DeepSeek, xAI (Grok), Moonshot AI (Kimi), Z.AI (GLM), MiniMax, Cohere |
| One key for the models of many | OpenRouter (also in one click), Vercel AI Gateway, OpenCode Zen and Go, Hugging Face |
| They run open models | Groq, Cerebras, Together AI, Fireworks AI, DeepInfra, NVIDIA, Novita AI, Venice AI, Ollama Cloud, Scaleway, OVHcloud, Nebius |
| They only create images, videos or sounds | fal, Replicate, Black Forest Labs, Stability AI, ElevenLabs, Runway, Luma, Ideogram, Recraft: see [Creating images, videos and sounds](#creating-images-videos-and-sounds) |
| OpenAI-compatible | any server that speaks the OpenAI chat completions API: vLLM, LM Studio, LiteLLM… |
| Ollama | models on your own hardware, in an Ollama you run |
| This server | models Bragnan downloads and runs for you: see [Models that run on this server](../operations/local-models.md) |
| ChatGPT plan | your ChatGPT plan, after you sign in with ChatGPT: see [Use a subscription you already have](subscriptions.md) |

Each kind declares what it can do (tools, images, embeddings, audio), and the list of its models which
ones read pictures: see [Pictures and models that read text alone](#pictures-and-models-that-read-text-alone).
Calls go through the egress guard. A server on a private address is reached only if an administrator allowed it.

### Adding one

**My Bragnan → Models → Add a provider** (or **Administration → Shared models** for everyone)
walks you through it: choose the service, make a key on its site (the dialog links to the page
where keys are made), paste it. Bragnan **tests the key before saving it**, by asking the service
for its list of models, a call that costs nothing. Some services (OpenRouter, Hugging Face, NVIDIA,
Novita AI, Venice AI, Ollama Cloud) show that list to anybody: Bragnan then also sends them a
request without any message, which they refuse for free once they have read the key. A key the service refuses, or one whose account
has no credit left, is not saved, and a new key never replaces one that works until it passes the
same test. A server of your own (Ollama, OpenAI-compatible) may just be switched off: if it does
not answer, **Save anyway** keeps it, to test later.

Until a model is connected, the sphere breathes a soft red and says so beside it, with a button
that opens this dialog. A message sent meanwhile stays in the composer, and the same dialog opens.

### Models that end

Services stop their models. Bragnan reads the list of each service again every day, and with OpenAI, Anthropic, Mistral and
OpenRouter that list says which day a model ends:

- the lists where you choose a model show that day, and put those models last;
- Bragnan no longer picks such a model by itself during its last 60 days;
- if you chose it, a notification tells you when 45 days are left, then once more in the last week, and opens the screen where you
  choose another one. The administrators are told for the models of everyone.

The other services take a model out of their list without a word: you are told the day Bragnan no longer finds it there.
Bragnan never changes your choice by itself, since models differ in price. OpenAI's older models for the voice and for pictures are the
exception: their replacement is used at once.

### Plans with rules of their own

- **Vercel AI Gateway.** Your gateway key works with your credits and with a
  [Token Pass](https://vercel.com/docs/ai-gateway/token-pass). Vercel ends a pass that is resold,
  pooled or lent to others: do not share such a provider with people outside your own team.
- **OpenCode Zen** is paid from your OpenCode credits. Its free models answer only inside OpenCode.
- **OpenCode Go** is a monthly plan for coding agents that send typical traffic. Bragnan says which
  conversation a request belongs to, as OpenCode asks, with an id that means nothing outside your
  server. A Go plan is for one person: keep it for yourself.

Plans sold for coding tools alone (Z.AI, Alibaba and Kimi coding plans) are not offered: use the
API key of the same service. Any other service that speaks the OpenAI API works as
**OpenAI-compatible server**, with its address (what comes before the name of a call, often ending in `/v1`) and its key
when it asks for one.

### Sharing a provider

A provider is yours alone unless an administrator shares it: then everyone on the instance can
use it, on the administrator's key, without seeing it. In **Administration → Shared models**, an administrator
turns **Share with everyone** on or off for their own and the shared providers at any time.

Turning it off makes the provider the administrator's own. Bragnan first says how many other
people, workspaces and voice settings use it. Their choices are kept but skipped: the next model
of their list answers, else the default provider, and nobody else sees the provider's prices. If
it is shared again, their choices work as before. Three providers stay shared: the one memory
search uses (choose another for it first), one on a private address such as a local Ollama (only
shared providers may reach one), and the one included by your host.

### A provider included by your host

Whoever hosts your instance can include model access. My Bragnan → Models then shows a provider
marked **Included**: it works without a key of yours, and nobody changes or removes it from the
interface. You can still add your own provider, which is then used for you instead.

If you host for others, or want one provider for a whole family or team, set
`BRAGNAN_MANAGED_PROVIDER_URL` (the base URL of an OpenAI-compatible API, `https://`),
`BRAGNAN_MANAGED_PROVIDER_KEY_FILE`, and preferably `BRAGNAN_MANAGED_PROVIDER_MODEL`; the name
shown comes from `BRAGNAN_MANAGED_PROVIDER_NAME`. The provider appears when the server starts,
follows the settings at each start, and goes away when the URL is removed.

To spare people the choice of a model, name one for each profile below with
`BRAGNAN_MANAGED_PROVIDER_MODEL_ECONOMICAL`, `BRAGNAN_MANAGED_PROVIDER_MODEL_BALANCED` and
`BRAGNAN_MANAGED_PROVIDER_MODEL_PERFORMANCE` (one left out uses `BRAGNAN_MANAGED_PROVIDER_MODEL`),
and a light model for simple requests with `BRAGNAN_MANAGED_PROVIDER_MODEL_LIGHT`. They apply to
everyone who chose no models of their own; My Bragnan → Models shows them.

## Profiles and fallbacks

Four profiles say how the agent trades cost against quality:
- **economical**;
- **balanced** (the default);
- **performance**;
- **local and private**, which uses only local models and fails rather than leave your
  infrastructure.

Your choice wins over your workspace's.

For each profile you can list up to five models in order. The next one is tried only when a model
fails before producing anything, and you see the switch. Fallbacks are never silent.

## When a model does not answer

A provider can be overloaded, or out of reach for a moment. Bragnan then:
1. **tries again**, up to five times, waiting a little longer each time (or as long as the provider
   asks, up to 30 seconds). The sphere says which attempt it is. A refused key or an unknown model is
   not tried again: it would fail the same way;
2. goes on with the **next models of your list**;
3. then with your **other providers**, the shared ones included, in the order of their list. A provider
   that has no credit left is passed over at once.

The two arrows on the card of a provider move it up or down, in **My Bragnan, Models** for yours and in
**Administration** for those lent to everyone. The first that is on and answers is the default.

The card also shows **what is left** at the services that say it to an ordinary key: Vercel AI Gateway,
OpenRouter, DeepSeek, Moonshot, Novita, ElevenLabs, MiniMax and Ollama Cloud. You see the credit, and a bar
for each limit with the time it is renewed. The others say it only on their own site. A Token Pass of
Vercel is shown as a part used, never in dollars: it is counted in credits of its own, and
[what they cover](https://vercel.com/docs/ai-gateway/token-pass) depends on the model.

In the local and private profile, only models of your own infrastructure take over, always. If
nothing answers, the sphere says why and offers **Try again**, which takes up the same request with what
it had already found, and **Choose another model**.

Some models think before they answer, and one may use all its room that way. It is asked once more with
more room, then once to answer without thinking at length, and then the next model takes over.

What went wrong is said in a sentence, with what you can do: the key was refused, there is no credit
left, the provider has a problem… **See the original error** shows what the provider answered, word for
word, to copy into a message to its support.

An administrator sets the number of attempts, from none to ten, and turns step 3 off in
**Administration → Shared models → When a model does not answer**.

## Pictures and models that read text alone

Many models read text alone, sometimes under nearly the same name as one that reads pictures. When you
send a photo:
- if the model does not read pictures and another model of your list does, that one answers, and the
  details of the request say so;
- otherwise your model answers without the picture and tells you so. Under its answer, a card says why,
  with a button to ask the same thing to a model of yours that reads pictures. Nothing is sent
  again: neither the words nor the files.

The list of **Choose a model** says which models read pictures, when their provider tells it. A
model you chose for a message is never replaced for this. PDF, Word, Excel, PowerPoint and text files
work with every model: their text is read on your server. The pages of a scan are pictures: see below.

## Scans and photos of text

A scanned PDF, or a photo of a letter or a receipt (PNG, JPEG, WebP), has no text in its file. A model that reads
pictures writes down what each page says, and Bragnan then uses it like any document: attached to a message, in **Files**, or in
**Memory → Documents**, where it can be searched and quoted. In the phone app, **Scan a document** behind the paperclip photographs a paper
document page by page and makes one PDF of it.

- Only the pages without text are read this way; the others cost nothing. 60 pages of one document are read at most.
- The model is one of yours, in this order: a model of your server made for reading, the model that answers you if it reads
  pictures, then the nearest one that does. To read on your own server, an administrator installs one in **Administration →
  This server → Local models**: search for `ocr` (GLM-OCR takes 1.4 GB).
- It counts in what you spend and stops at your limits. What was read before is kept.
- A model may misread a word or a figure. Bragnan knows which pages were read this way, and **Memory → Documents** shows
  how many. A document that could not be read says why, with **Read it again**.

An administrator turns it off for everyone in **Administration → Features**.

## When a request goes round in circles

A model sometimes repeats an action that brings nothing new. Bragnan tells it, then stops repeating
the action, then makes it start afresh once from what it already learned, with your performance
models if you have some. If that is not enough, it tells you what it found and asks one question,
with answers to choose from. A request that reached one of its limits offers **Continue**: it goes on
from where it stopped.

## Creating images, videos and sounds

Ask for it: "draw a logo for my bakery", "make the sky of this photo orange", "a ten-second video of
waves", "read this text aloud into a file". Bragnan asks a service you connected, and shows the
result under its answer. It is also in Files.

| To create | Services |
|---|---|
| Images, and changes to yours | OpenAI, Gemini, xAI, MiniMax, Z.AI, OpenRouter, Vercel AI Gateway, DeepInfra, Venice AI, fal, Replicate, Black Forest Labs, Runway, Luma, Ideogram, Recraft, ElevenLabs |
| Videos | Gemini, xAI, MiniMax, Z.AI, OpenRouter, Venice AI, fal, Replicate, Black Forest Labs, Runway, Luma, Ideogram, ElevenLabs |
| Music | Gemini, OpenRouter, Venice AI, fal, Replicate, Runway, Stability AI, ElevenLabs |
| Sound effects | Venice AI, fal, Replicate, Runway, Stability AI, ElevenLabs |
| Speech, into a file | OpenAI, ElevenLabs |

An OpenAI-compatible server of your own can create images and speech, when it offers them. Models
that [run on this server](../operations/local-models.md) create images, videos, music, sounds and
speech, and nothing leaves it.

- **Which model creates** is chosen in **My Bragnan → Models → Models for**, under **Creating**: up to
  five models in order for each kind. Without a choice, the first connected service that can do it is
  used, and the screen names it.
- **You are asked first**, each time: the question says which service and model, which of your pictures
  leave, and the price when you entered one. Change that in Permissions.
- **Budgets** are checked before the service is asked. Enter the price per image, second, file or
  thousand characters in **Usage & budgets**.
- **The next model** takes over when a service does not answer, as
  [for answers](#when-a-model-does-not-answer). A description one service refuses is not sent to
  another.
- In the **local and private** profile, nothing is sent to a service outside your infrastructure.
- A video takes a few minutes. You can leave the page: it goes on, even if the server restarts.

A service that only creates does not answer messages: you also need a model that does.

**When nothing you connected can create what you asked for**, Bragnan does not stop at "I cannot". An administrator gets a card under the
answer, with the services that do it and a button to the screen where one is added. Anyone else can send the request to the
administrators in one press, or add a service of their own. As soon as one is there, whoever asked is told and can go on.

## Choosing a model for a message

The **+** button of the message box has **Choose a model**. Its list holds the models you
can choose, grouped by provider, and says which one is in use; a long list has a search field. Pick
one, then:
- **For the next message only**: it answers your next message, then your settings choose again;
- **For every message from now on**: it answers every message until you change it, on all your
  devices;
- **Use my settings**: back to your profile and its models.

A chip above the message box shows the chosen model; its tooltip says for which messages, and ×
goes back to your settings. **See everything about this request**, in the bar of the answer, says which model you chose, and Activity marks the
run "chosen by you".

A chosen model answers as it is, even in the local and private profile: no light model first, and
another one takes over only [when it does not answer](#when-a-model-does-not-answer), unless an
administrator turned that off. If it cannot be used (its provider was removed or turned off, it is no
longer offered or no longer allowed), the sphere says so and offers **Choose another model** or
**Use my settings**. A model you chose for every message that is no longer allowed is removed,
and you are told once. Budgets apply as usual.

### Who may choose

- **Administration → Shared models → Choosing a model per message** (instance administrators):
  **Nobody**, **Everyone, any model they can use** (the default) or **Everyone, from a list** of
  model names, whatever provider people reach them through.
- **People → a shared space's card** (its owners and administrators): the same three choices for
  work in that space, off by default. The instance's setting applies too. Your personal space
  follows the instance.

When choosing is off, **Choose a model** in the **+** menu is shown off with the reason. A model
you chose for every message that a space does not allow is kept, and simply not used while that
space is open; the chip says so.

## How much it thinks

Many models think before they answer. In the composer, **+** → **Thinking** says how much, for the next message:

- **Automatic**: the model decides, as it usually does. This is where everybody starts.
- **Quick**: little thinking, or none. The answer comes sooner and costs less; it is less sure on a hard question.
- **Deep**: more thinking than usual. Better on a hard question; slower, and it costs more, as thoughts are paid like what
  is written.

What it brings depends on the model. One that already thinks a lot by itself, such as DeepSeek V4 Flash, gains little from
**Deep**: on the few hard questions we tried, its answers were no better. **Quick** makes a clear difference there.

What the model in use does not allow is greyed out, with the reason: some models always think, some never do, and some already
think as much as they can. If another model takes over and cannot follow, it answers as it usually does, and the request's
details name it. In the terminal: `bragnan ask --think deep "…"`, or `/think deep` in a conversation.

It works with OpenRouter, Vercel AI Gateway, Anthropic, Gemini, OpenAI and a ChatGPT plan. The other services do not say what each of their models takes.

An administrator can turn the choice off for everyone in **Administration → Shared models**.

## Comparing models

**Which model answers you best?** In the menu of a message you sent, the three dots beside it, choose **Compare models**, then up to
three other models among those you may choose. Their answers are written side by side, with what each one cost, its tokens and its time.
**Go on with this answer** keeps one: what you ask then goes on from it. The others stay, as
[versions of your message](features.md#change-a-message).

These answers read and search, and nothing else: three models that each send an email would send it three times. When your message asks for
such an action, each one shows what it would write; ask for the action once you have kept an answer. An answer is paid like a
message, and counts in your budgets. On a phone, the arrows under your message go from one answer to the other. In a terminal:
`bragnan requests compare`. An administrator turns it off in **Administration → Features**.
([ADR-0200](../architecture/adr/0200-comparing-models.md))

## The performance models for code

When a request runs code, writes an app or writes an automation's program, Bragnan moves to the
models of your **performance** profile, if you have some (or your host names one), and stays there
for the rest of the request. The details of the request say so. A helper the assistant starts for code works on
the performance models from the start, while the assistant itself stays where it was.

This never happens for a model you chose, in the local and private profile, or when your profile
already is performance. An instance administrator turns it off in **Administration → Shared
models → Use the performance models when Bragnan writes code**; it is shown off with the reason
when nobody has performance models.

## Prices: entered, never invented

Provider prices change and depend on your contract, so Bragnan ships none. In
**My Bragnan → Usage & budgets** for your own models, or **Administration → Limits & prices** for
the shared ones, enter the price per million tokens of the models you use (input, output,
and cached input when the provider discounts it), or per image, second, file or thousand characters
for the models that create, with the date it applies from. Each call is
priced with the price in force when it happened.

A model without a price has an **unknown** cost, shown as such, never as zero. When a provider
does not report token counts, Bragnan estimates them and marks the call as estimated.

## Prompt caching

Most of a request repeats from one call to the next: the instructions, the tools, the conversation
so far. Bragnan sends what repeats first and what changes (the date, what it remembers for this
request) last, so that providers can reuse it at a lower price. Most providers do this by
themselves. Claude models, directly or through OpenRouter, need to be asked, and Bragnan does it
for you. They bill the first write a little more than plain input: enter that price too if you
want exact costs. Short conversations are under the size providers cache.

## Long conversations

A model is sent the past of the conversation with each message: the longer it is, the more each message costs, and the less precise the answers get. Other
assistants call the remedy "compacting the context". Bragnan does it by itself:

- **The older messages become notes**: what you asked, what was decided, the names, the dates and the numbers. The last messages stay word for word.
- **You wait for nothing**: the notes are written after an answer, by the light model when you have one.
- **You lose nothing**: every message stays on your screen and in the search. When you delete one, the notes that may tell of it go too.
- **A long request does the same with its work**: the pages it read and what its tools gave.

An administrator chooses in **Administration → Shared models → Long conversations** whether this is on, and from how many thousands of tokens. It is on, from 60. With
more, more of the exact words are kept, and each message of a long conversation costs more. A model that takes less than that gets notes sooner, when its
service says how much it takes. Off, the start of a long conversation is no longer sent, and a long request costs more and may go over what its
model takes.

## Budgets

A budget limits money, tokens or both, for the instance, a workspace, a person or Bragnan. It
covers a day, a week, a month or the whole history. Each budget has an alert threshold, and is
either:
- **hard**: calls that would exceed it are refused;
- **soft**: it only alerts.

The check happens in the database before each call, under a lock. Several runs at once cannot
overspend together.

## Seeing what it costs

[Statistics](../operations/statistics.md) shows cost, tokens and runs per day. It breaks them down
by model, provider, agent, workspace and person, and shows what caching saved. You can export them
as CSV or JSON.
