# ADR-0010: Model profiles, usage accounting and budgets

Status: Accepted · Date: 2026-12-05

## Context
Users connect several model providers: cloud APIs that charge per token, and local servers that cost
nothing per call. They need to choose how the agent trades cost against quality, to keep their data
on their own machines when they want to, and to cap spending without surprises. Cost figures must be
honest. Provider price lists change often and differ by region and contract, so Bragnan cannot ship
correct prices.

## Decision

### Prices are entered, dated and never invented
- `model_prices` holds manual prices per provider and model, in micro-units of the instance currency
  per million tokens (input, output, optional cached input), with an `effective_from` date and an
  optional source note. A usage record is priced with the price in force when the call happened.
- A model without a price has an **unknown** cost (`NULL`), never zero. The interface says so.
- The instance has one currency (`instance_settings.currency`, ISO 4217, administrators only).
  Changing it converts nothing. Prices and money limits are re-entered by people.

### Usage records
- Each model call writes one `usage_records` row: run, step, provider, model, tokens in, out, cached
  and reasoning, cost and currency. The run's totals and a `usage` event are written in the same
  transaction.
- When a provider reports no token counts, Bragnan estimates them (characters / 4) and flags the row
  `estimated`.

### Profiles and routes
- Profiles: `economical`, `balanced`, `performance`, `local_private`. The user's choice wins, else the
  workspace's, else `balanced`.
- For each profile, `model_routes` holds an ordered list of at most 5 models: the first, then
  explicit fallbacks. The user's own list replaces the workspace's entirely (no mixing). Without a
  list, the default provider is the only choice.
- A fallback is tried only when a model fails **before producing output**. Each switch emits a
  `model.fallback` event that the user sees. Fallbacks are never silent and never implicit.
- `local_private` only accepts local providers: an Ollama-type kind, or a server an administrator
  explicitly allowed on a private address. With no local model, the run fails with `no_local_model`.
  It never leaves the user's infrastructure.

### Budgets
- A budget limits money and/or tokens for the instance, a workspace, a user or an agent, per UTC day,
  week, month or in total. It has an alert threshold (percent) and is either **hard** (stop) or
  **soft** (alert only).
- Enforcement happens in the database under row locks. Before each model call, `budget_reserve`
  holds the worst case (estimated input + maximum output tokens, priced if known) against every
  applicable budget. If the strictest hard budget would be exceeded, the call is refused and the
  model is never called. Holds expire after 15 minutes, so a crashed run cannot block a budget, and
  maintenance deletes expired rows.
- After the call, `budget_settle` replaces the hold with the actual usage. It raises each alert at
  most once per budget, period and level (`alert`, `exceeded`) and emits `budget.alert` events.
- A hard stop ends the run with stop reason `spending_limit` and a plain message saying which limit
  was reached. A soft budget only alerts.
- Permissions (row-level security): instance budgets are for administrators. Workspace budgets are
  for the workspace's owners and admins. User and agent budgets are for the user, except a budget an
  administrator set on someone else (`set_by_admin`), which only administrators can lift.
- Hardening found along the way: the application role may only update the specific columns it
  needs on `users`, `workspaces` and `agents`. It can no longer write privilege columns, such as the
  role of an account (ADR-0096).

## Consequences
- Costs are exact for priced models and visibly unknown otherwise. Self-hosters keep control of their
  price data, at the cost of entering prices themselves.
- The reservation is pessimistic: near a limit, a call may be refused even though its real cost
  would have fit. We accept this to guarantee that hard limits are never exceeded, even by parallel runs.
- Fallbacks only cover failures before output. A model that fails mid-answer fails the step (the
  normal retry policy applies) rather than being silently replaced.
- Tasks (T-001+) will reuse budgets and profiles per task.

## Addendum (2026-12-20): new attempts and other providers

[ADR-0085](0085-requests-that-hold-on.md) adds two steps around the fallbacks: a call that failed
for a passing reason is made again before the next model is tried, and once the list is exhausted
the other providers the person can use take over, unless an administrator turned that off. Fallbacks
are still never silent, and `local_private` still never leaves the user's infrastructure.

## Addendum (2026-12-17): taking a shared provider back

An administrator can share a provider of theirs, or take a shared one back; before, sharing was
decided once, when adding it.
- Taking it back makes that administrator its owner. Routes and voice settings of other people are
  kept, not rewritten: routing already skips a provider the person cannot see, and the choices
  come back with the provider. Voice says to choose another provider instead of failing as
  "not found".
- `GET /providers/{id}/sharing` answers administrators with counts of who uses it. Other people's
  routes and voice settings are not readable across accounts, so a `SECURITY DEFINER` function
  counts them and returns nothing else.
- It is refused, with a code on `shared`, for the provider of memory search (`memory_search`), the
  host's provider (`managed`), and one that only works on a private address (`private_address`):
  the database never allows private addresses to a personal provider. One that was merely allowed
  to use them and has a public address loses that right and keeps working.
- There is one default per owner: a provider that changes hands becomes the default only where
  there is none.
