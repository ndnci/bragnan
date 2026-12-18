# ADR-0070: Subscriptions people already pay for, used for models

Status: Accepted · Date: 2026-12-18

## Context
Bragnan reaches models with API keys (P-008). Many people already pay for a plan (ChatGPT,
OpenRouter credits, Claude, Gemini, Mistral) and ask whether Bragnan can use it, as some other
agents do. Only paths the provider documents for other apps are acceptable: an unofficial or
reverse-engineered sign-in breaks the provider's terms and can get the person's account
suspended. What each provider documents (read 2026-12-18):

- **OpenAI** documents "ChatGPT plan usage" for open-source and locally hosted apps
  (developers.openai.com/siwc/token-sharing-open-source): OAuth with PKCE, a nonce and an ID
  token; a dynamic registration (`client_id=dynamic_agent_client`, `agent_name_hint`, a stable
  opaque `ext_agent_host_id`) that issues a `client_id` per user and workspace, to reuse later;
  the redirect is an HTTP loopback `http://127.0.0.1:<port>/auth/callback` (only the port may
  vary); the scope `chatgpt.tokens.use.direct` with the resource `https://api.openai.com/v1`; the
  Responses API only, `store: false` and `stream: true`; refresh tokens that rotate; revocation.
  No client secret and no per-app key. Paid or remotely hosted apps are asked to fill in an
  interest form. A remote VM signs in locally and receives the credentials over SSH.
- **OpenRouter** documents OAuth PKCE for apps (openrouter.ai/docs/guides/overview/auth/oauth):
  the person approves at OpenRouter, the app exchanges the code for a user-controlled API key.
  Without a callback, OpenRouter shows the code to paste.
- **Anthropic** does not permit third-party apps to offer Claude.ai login or to route requests
  through Free, Pro, Max or Ultra plan credentials (code.claude.com/docs/en/legal-and-compliance).
- **Google** says that piggybacking on Gemini CLI's sign-in from other software violates its
  terms (geminicli.com/docs/resources/faq/).
- **Mistral** Pro and Team plans include a monthly API allowance that other apps' use counts
  towards (docs.mistral.ai/admin/billing-usage/subscriptions): a normal API key already uses it.
- **GitHub** documents a Copilot SDK that runs GitHub's Copilot runtime with a user's Copilot
  subscription (docs.github.com/en/copilot/how-tos/copilot-sdk/auth/authenticate): a runtime, not
  a model API.

## Decision
- **ChatGPT plan, a provider kind of its own (`chatgpt`)**, added only by signing in
  (`kind: sign_in_required` for a key), personal only (`shared: personal_only`; a database check
  requires an owner and a connection). The sign-in is OpenAI's flow above, through the OAuth
  connection manager (ADR-0024): the attempt's state, nonce and PKCE verifier are sealed and
  bound to the session that started it; the ID token is checked against OpenAI's keys (issuer,
  audience, expiry, nonce); the granted scopes must include `chatgpt.tokens.use.direct`
  (otherwise outcome `plan_off`, no provider, and the next try asks for consent again); a
  returning sign-in must come back for the same client and the same account
  (`account_mismatch`). Tokens and the ID token are sealed in `oauth_connections` (provider
  `chatgpt`, purpose `model`); refreshes rotate under the connection's lock; removing the provider
  revokes the refresh token. Issued clients are kept in `chatgpt_registrations` (per person); one
  host ID per instance, `instance_settings.agent_host_id` (`urn:uuid:` v4), made by the migration.
- **The loopback redirect.** The redirect is `http://127.0.0.1:<public URL port>/auth/callback`,
  available only when the public URL is plain HTTP on `localhost`, `127.0.0.1` or `[::1]`;
  otherwise the button is off with `loopback_only`. The web app forwards `/auth/callback` to the
  API, which only passes the answer on to `/api/v1/providers/chatgpt/finish` under the public URL,
  where the session cookie is present and finishes it (outcome in `#models=…`). Copying
  credentials to a remote server is not implemented.
- **Adapter.** `bragnan_providers::chatgpt` speaks the Responses API as OpenAI's guide requires:
  history in `input`, instructions in `instructions`, `store: false`, `stream: true`, tools in one
  namespace, no sampling parameters, success only on `response.completed`. Plan errors
  (`subscription_sharing_*`) become provider errors; the usage limit links to ChatGPT's usage
  settings. A `TokenSource` in `ProviderConfig` gives each request a fresh access token, so long
  runs outlive the token's hour.
- **OpenRouter in one click.** `POST /providers/openrouter/connect` starts OpenRouter's PKCE flow
  and the callback (or, for a plain-HTTP address on a local network, the pasted code) makes a
  normal `openrouter` provider with the key sealed like a typed one. Typing a key still works.
- **Claude** is shown as not available, with Anthropic's reason and the API-key path. **Gemini,
  Mistral, Copilot**: explained in the user guide, nothing built.
- **Hosted instances.** Nothing is turned on for paid or remotely hosted instances: OpenAI asks
  such services to apply first.
- **Tests.** The service addresses (`BRAGNAN_CHATGPT_ISSUER`, `BRAGNAN_CHATGPT_API_URL`,
  `BRAGNAN_OPENROUTER_URL`) may be moved only outside production, to a stand-in: `bragnan_oauth::
  stand_in` for Rust tests, `apps/web/e2e/fake-subscriptions.mjs` for the browser story. A
  provider may then reach that stand-in's address, and only that one.

## Consequences
- People with a ChatGPT plan can use Bragnan on their own computer without an API key, within
  their plan's limits, and see in the provider card that the plan is used.
- A server reached at another address cannot use a ChatGPT plan until credential transfer is
  built; the button says so.
- OpenAI calls this a preview: its rules (scopes, error codes, supported tools) may change, and
  the adapter follows them.
