# ADR-0076: Choosing a model per message, and the performance models for code

Status: Accepted · Date: 2026-12-18

## Context
Which model answers is decided by the person's profile and routes (ADR-0010): a light model for
simple requests, the profile's models in order, explicit fallbacks. People also want to say "this
one, now" for a message (a long document, a hard question) without changing their profile, and
some want a model for every message until they change it. Administrators of an instance and of a
shared space need to keep that within what they pay for.

Separately, writing code (running it in the sandbox, writing an app, an automation program) is
where a stronger model matters most, and a request does not say beforehand that it will write
code. Helpers started with `delegate` for code have the same need.

## Decision

### Choosing a model
- **Where.** The message box's **+** menu has **Choose a model**. It opens a window that lists
  the models the person can choose, grouped by provider, searchable, the one in use marked, with
  **For the next message only**, **For every message from now on** and **Use my settings**. A
  chip above the message box shows the choice (tooltip: for which messages, and when it does not
  apply here), with × to go back to the settings.
- **Precedence**: the message's choice, else the kept choice, else the profile and its routes.
  A kept choice is stored per person (`model_choices`, one row, row-level security on
  `tenant_id` and `user_id`); the next-message choice is not stored, it is sent with the message
  (`model: {provider_id, model}` on `POST /api/v1/runs`). Automations, imports and MCP calls never
  use a kept choice: it is a choice about the person's own messages.
- **A chosen model answers as it is**: no light model first, no fallback, no escalation, even in
  the local and private profile (choosing a model is the person's explicit decision). When it
  fails, the run fails with the provider's error, and the answer offers **Choose another model**
  and **Use my settings**. Usage and budgets apply as for any call. The run records the model, who
  chose it (`message` or `kept`) and the space whose setting allowed it; Activity shows a
  "chosen by you" badge.
- **Which models can be chosen**: the models of every enabled provider the person may use (their
  own, the shared ones, the host's), as `default_model`, listed models and the host's per-profile
  models. A provider that is gone or off, or a model it no longer offers, is refused.
- **Who decides.**
  - The **instance** (Administration, Shared models; instance administrators): `off`, `all`
    (default) or `list` (up to 200 model ids, whatever provider they come through). Changed only
    through `set_model_choice`, a `SECURITY DEFINER` function that refuses anyone who is not an
    instance administrator (`42501`).
  - Each **shared space** (People, its card; its owners and administrators, through the
    `workspaces_admin_update` policy): `off` (default), `all` or `list`, on top of the instance's.
    A personal space has no setting (a `CHECK`): it follows the instance.
  - Runs always live in the person's own workspace (ADR-0067), so the space that applies is the
    one open in the app, sent as `workspace_id` with the message and the choice requests. A space
    the person is not a member of is refused.
- **Checked on the server, with stable codes** (`fields[].code`): `model_choice_off` and
  `model_not_allowed` (403), `model_unavailable` and `model_unknown` (422). The check runs when the
  message is sent and again when the run starts. The model the LLM uses never changes these
  settings: they have no tool, and the settings catalog lists them read-only.
- **A kept choice that is no longer allowed** (instance off or list, provider removed, model gone)
  is removed, and the person is told once: the message is refused with `409` and `kept_model`,
  translated as "that choice was removed, send again". A kept choice refused only by the open
  space's setting is kept and simply not used there; the chip says so.
- API: `GET`, `PUT`, `DELETE /api/v1/models/choice` (the person's), `GET
  /api/v1/admin/models/settings`, `PUT /api/v1/admin/models/choice`, `GET` and `PUT
  /api/v1/workspaces/{id}/model-choice`. Every change is audited: `admin.models.choice`,
  `workspace.models.choice` (mode and number of models).

### The performance models for code
- **The list of tools that write code is in one place** (`tiering::WRITES_CODE`): `run_code`,
  `run_code_online`, `app_draft_write`, `app_draft_build`, `create_automation_script`,
  `update_automation_script`, `test_automation_script`.
- **When a turn asks for one of them** and the model in use is not one of the performance
  profile's, the run moves to the performance profile's models (resolved as the routes resolve
  `Profile::Performance`, the host's performance model included) and that turn is asked again,
  the same way a light model hands over to the main one. The rest of the run stays there. The run
  records `performance_reason = writes_code`, emits `model.routed` with tier `performance`, and
  the answer and Activity say why.
- **Never** when the model was chosen by the person, in the local and private profile, when the
  profile already is performance, or when there are no performance models or they start with the
  same model. Moving there is not a fallback: a failing performance model does not fall back into
  the other tiers, and a failing main model does not fall back into the performance ones.
- **`delegate` takes `kind`** (`general`, default, or `code`). A helper for code starts on the
  performance models (`performance_reason = code_helper`); the main agent stays where it is.
- **An instance setting** (Administration, Shared models): "Use the performance models when
  Bragnan writes code", on by default, instance administrators only (`set_code_on_performance`,
  audited as `admin.models.code_on_performance`). It is shown off with its reason when nobody has
  performance models and the host names none (`performance_models_configured()`, a yes or no for
  administrators only).

## Consequences
- A person can spend more than their profile would on one message; budgets still apply, and an
  administrator can turn choosing off or narrow it, for the instance or a space.
- A chosen model that fails is not retried with another one. That is the point of choosing, and
  the answer offers the way back.
- Code costs more by default where performance models exist. An administrator turns it off in one
  place.
- A space's setting is applied with the space the app has open; a request made through the API
  without `workspace_id` follows the instance's setting only.

## Alternatives considered
- **Storing the next-message choice on the server.** It would outlive the message it was for and
  need its own cleanup. Rejected: it travels with the message.
- **A chosen model as the first of the profile's list, with its fallbacks.** The person would get
  a model they did not choose without asking. Rejected (ADR-0010: fallbacks are explicit).
- **Escalating for code from the request's words.** Unreliable, and the tool call is a certain
  sign. Rejected.
- **Lists of provider and model pairs.** Providers differ per person (their own keys); model ids
  are what an administrator knows. Rejected for model ids.

## Addendum (2026-12-20): when a chosen model fails

[ADR-0085](0085-requests-that-hold-on.md) changes one thing here: a chosen model that does not answer
after several attempts is followed by the models of the profile, then by the other providers of the
person, unless an administrator turned that off (Administration → Shared models). The window where
the model is chosen says which of the two applies, and the switch is shown. Everything else stands:
no light model first, no escalation, no move to the performance models.
