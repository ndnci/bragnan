# ADR-0050: A model provider supplied by the host

Status: Accepted · Date: 2026-12-13

## Context
Model providers are rows of the instance: someone picks a kind, types a key and tests the
connection (P-008, ADR-0010). That is right for a self-hosted instance, where the person who
installs it also owns the keys.

Someone who hosts instances for others may want to include model access: the person who signs up
should be able to talk to their assistant at once, without creating an account at a model vendor.
The host then runs an OpenAI-compatible API of its own, gives each instance a key for it, and
counts usage there. The settings a control plane may set (ADR-0035) had no way to say so, so the
only path was a manual step in Settings → Models, with a key the customer was never meant to
handle.

Two shapes were weighed:
- **A provider that exists only in configuration**, resolved at run time beside the stored ones.
  Rejected: model routes, usage, budgets and voice all refer to a provider row, and each would
  need a second path.
- **A stored provider written from the settings.** Chosen: everything that works with a shared
  provider keeps working, and one flag says who owns its settings.

## Decision
- **Settings.** `BRAGNAN_MANAGED_PROVIDER_URL` turns it on: the base URL of an OpenAI-compatible
  API, `https://` only (`http://` on loopback outside production, for tests), without a query or
  credentials. `BRAGNAN_MANAGED_PROVIDER_KEY_FILE` (or `BRAGNAN_MANAGED_PROVIDER_KEY`) is required
  with it. `BRAGNAN_MANAGED_PROVIDER_NAME` is the name shown (default "Included models") and
  `BRAGNAN_MANAGED_PROVIDER_MODEL` the model used until someone picks another.
- **One managed row.** `model_providers.managed` marks a shared provider of kind
  `openai_compatible`, at most one per tenant. Its key is sealed with the envelope like any
  provider key (purpose `provider.key`): the settings are the source, the row is what runs use.
- **Written on the system path** by `providers::ensure_managed`, when the API and the worker
  start and right after the first administrator is created (the setup link, `bragnan admin
  create`), so a new instance answers without a restart. It needs an administrator to exist,
  because a provider row names who created it. Calling it again changes nothing; the key is
  sealed again only when it differs from the stored one, which is how a host rotates a key:
  replace the file, restart. A failure is logged and never keeps the instance from starting.
- **Default only when there is none.** The managed provider becomes the shared default if no
  shared provider is the default. An administrator who makes another provider the default keeps
  that choice across restarts, and can choose the managed one again.
- **Read-only inside the instance.** Its name, address, key, model and enabled state cannot be
  changed and it cannot be removed, by anyone: the API answers 409, and row-level security
  refuses to insert or delete a managed row from a request transaction. People still add their own
  providers, which come first for them as before, and model routes may name the managed
  provider's models.
- **Removed with the setting.** Starting without `BRAGNAN_MANAGED_PROVIDER_URL` deletes a managed
  row left from before; routes that named it are skipped as for any removed provider.
- **Nothing is weakened.** The real-model guard applies (ADR-0037): development outside the dev
  VM writes no managed provider. Calls go through the egress guard like any provider; only a
  loopback `http://` address, which the configuration accepts outside production alone, is marked
  as a private destination.
- **The cloud contract** (ADR-0035) lets a control plane set the URL, the name and the model, and
  name the key as a secret reference. The key's value never crosses that API.
- **In the interface**, Settings → Models shows it with an "Included" badge and no controls
  besides "Use by default" for administrators. Its address and key hint are not shown.
- Every change is audited: `provider.managed.create`, `.update` (with whether the key changed)
  and `.remove`, with the system as the actor.

## Consequences
- A host can give every instance working models with three settings and one secret. What the
  usage costs and who pays is the host's business, counted at its own API; the instance's usage
  statistics and budgets (ADR-0010) work as for any provider, with prices the instance knows.
- The host's API sees the prompts sent to it, like any model provider. A customer who does not
  want that adds their own provider or a local one; the managed provider does not prevent it.
- Without `BRAGNAN_MANAGED_PROVIDER_MODEL` (or a model for the profile, see the addendum) the
  first run fails with "choose a model" until the model list has been fetched, and nobody inside
  the instance can pick the model of a managed provider: a host should set it.
- Someone who hosts their own instance can use the same settings to give a family or a team one
  provider nobody can break from the interface.

## Addendum: a model for each profile
A host that supplies the models wants people to choose nothing at all, and still get a cheaper or
a more capable model when they pick another profile (ADR-0010) and a light model for simple
requests (ADR-0012).

- **Settings.** `BRAGNAN_MANAGED_PROVIDER_MODEL_ECONOMICAL`, `_MODEL_BALANCED` and
  `_MODEL_PERFORMANCE` name the model of each profile; one left out uses
  `BRAGNAN_MANAGED_PROVIDER_MODEL`. `BRAGNAN_MANAGED_PROVIDER_MODEL_LIGHT` names the light model.
  All are optional, and the cloud contract lets a control plane set them.
- **Kept on the managed row** (`model_providers.profile_models`, written by `ensure_managed`),
  not copied into anyone's routes. Unlike the default model, they follow the settings exactly:
  a model removed from the settings is gone at the next start, and removing the provider leaves
  nothing behind.
- **Used last.** The order is unchanged: a person's own list for the profile, else the
  workspace's, else the default provider. Only at that last step, and only when the default
  provider is the managed one, the profile's model and the light model come from the host. A
  person's or a workspace's list replaces them entirely, light model included, and a provider of
  their own still comes first.
- **Never in private mode.** The managed provider is not a local provider, whatever its address:
  `local_private` neither falls back to it nor accepts it in a list.
- **Shown, not editable.** `GET /providers` returns `profile_models` for the managed provider
  (each profile with the default applied), and Settings → Models lists them.

## Not in this decision
- The host's model API, its keys, its prices and its metering.
- Several managed providers, or managed providers of other kinds.
