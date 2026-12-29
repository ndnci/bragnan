# Use a subscription you already have

Bragnan usually talks to models with an API key, billed by the token. If you already pay for a
plan, some providers let other apps use it. **My Bragnan → Models → Use a subscription you
already have** shows what works on your instance.

## In short

| Provider | Can Bragnan use your plan? | How |
|---|---|---|
| ChatGPT (Plus, Pro, Business...) | Yes, on the computer Bragnan runs on | **Continue with ChatGPT** |
| OpenRouter | Yes | **Connect OpenRouter**, in one click |
| Claude (Pro, Max) | No: Anthropic does not allow it | A Claude API key |
| Gemini (Google AI Pro, Ultra) | No: Google does not allow it | A Google AI Studio or Vertex AI key |
| Mistral (Le Chat Pro, Team) | Your plan includes API use | A Mistral API key from the same organization |
| GitHub Copilot | Not in Bragnan | A provider's own API key |

None of this needs a partnership with these companies for an instance you run yourself. Bragnan
uses only the ways each company documents for other apps, and never an unofficial one: those can
get your account suspended.

## ChatGPT

OpenAI offers open-source apps a documented way to use a person's ChatGPT plan: **Sign in with
ChatGPT** for open-source apps
([OpenAI's documentation](https://developers.openai.com/siwc/token-sharing-open-source)).

1. Click **Continue with ChatGPT**. OpenAI's page opens in the same tab.
2. Sign in and allow Bragnan to use your plan.
3. You come back to Bragnan. A **ChatGPT plan** provider appears in your providers, with the models
   your plan offers.

What it means:
- **It is yours alone.** A ChatGPT plan cannot be shared with other people on the instance.
- **It counts towards your plan's limits**, as when you use ChatGPT. **Manage usage** opens
  ChatGPT's settings, where you see your usage and can turn this off. When the limit is reached,
  Bragnan says so and links there.
- **Bragnan never sees your password.** It keeps the tokens OpenAI gives it, encrypted, and renews
  them by itself. **Disconnect** revokes them at OpenAI.
- **Bragnan asks OpenAI not to store its requests** (`store: false`), and it cannot read your
  ChatGPT conversations.
- Only Bragnan's chat uses the plan. Embeddings, transcription and speech still need a provider
  with an API key.

### Only on the computer Bragnan runs on

OpenAI sends the browser back to `http://127.0.0.1` after the sign-in: to the computer where the
browser runs. It works when Bragnan runs on your own computer and you open it at
`http://localhost:<port>` or `http://127.0.0.1:<port>`. On a server you reach at another address,
the button is turned off and says why.

For a server, OpenAI documents signing in on your computer and copying the credentials to the
server over SSH
([self-hosted VMs](https://developers.openai.com/siwc/token-sharing-open-source/self-hosted-vms)).
Bragnan does not offer this yet.

### Is it allowed?

Yes, for an open-source app that people run themselves, which is what OpenAI's documentation for
open-source apps covers. It needs no agreement and no key from OpenAI: each instance registers
itself the first time someone signs in.

A paid or remotely hosted service (Bragnan hosted for others, for example) is a different case:
OpenAI asks such services to fill in its
[interest form](https://openai.com/form/sign-in-with-chatgpt-interest/) first. Bragnan does not
turn this on for hosted instances.

## OpenRouter

OpenRouter documents a one-click connection for apps
([OAuth PKCE](https://openrouter.ai/docs/guides/overview/auth/oauth)): you sign in at OpenRouter,
approve, and OpenRouter makes a key for Bragnan, paid from your OpenRouter credits. Bragnan keeps
the key encrypted, like a key you type.

1. Click **Connect OpenRouter**. OpenRouter's page opens.
2. Approve. You come back with the key saved and the models listed.

If Bragnan is at a plain `http://` address on your local network, OpenRouter cannot send you back
to it: its page shows a code instead, which you paste in Bragnan.

To revoke the key, remove the provider in Bragnan and delete the key named **Bragnan** in your
[OpenRouter keys](https://openrouter.ai/settings/keys). Adding a key by hand still works.

### What OpenRouter is told of Bragnan

OpenRouter has a public page for each app that uses it ([app attribution](https://openrouter.ai/docs/app-attribution)). With each request, Bragnan
says which app it is: its name, the website of the project and the category `personal-agent`. These are the same for everybody.

**No personal data is added**: not your name, your messages or the address of your server. As with any service, OpenRouter receives the messages
it answers, with your key. What it counts for its page is how much Bragnan is used as a whole, and with which models.

To send none of it, turn off **Tell OpenRouter that I use Bragnan**, when you add OpenRouter or later on its card. The other services are never told.
A Bragnan you build yourself says its name only, and is on no page.
([ADR-0240](../architecture/adr/0240-openrouter-knows-the-app.md))

## Claude

Anthropic's terms do not let apps other than its own use Claude Free, Pro, Max or Ultra plans:
"Anthropic does not permit third-party developers to offer Claude.ai login into their own
applications, or to route requests through Free, Pro, Max, or Ultra plan credentials on behalf of
their users"
([legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)).

To use Claude in Bragnan, create an API key in the
[Claude Console](https://console.anthropic.com/settings/keys) and add **Anthropic** as a provider.

## Others

- **Gemini.** Google says that using Gemini CLI's sign-in from other software is against its terms
  and can get the account suspended
  ([Gemini CLI FAQ](https://geminicli.com/docs/resources/faq/)). Use a key from
  [Google AI Studio](https://aistudio.google.com/apikey) or Vertex AI.
- **Mistral.** The Pro and Team plans include a monthly API allowance, and use from other apps
  counts towards it
  ([Mistral subscriptions](https://docs.mistral.ai/admin/billing-usage/subscriptions)). Create an
  API key in the same organization and add **Mistral** as a provider.
- **GitHub Copilot.** GitHub's Copilot SDK can use a Copilot subscription, but through GitHub's own
  Copilot runtime ([Copilot SDK](https://docs.github.com/en/copilot/how-tos/copilot-sdk/auth/authenticate)),
  not as a model API. Bragnan does not use it.
