# ADR-0009: Agent tools, permission policy and the bounded agent loop

Status: Accepted, amended by ADR-0054 (standing approvals from purchase rules) and [ADR-0097](0097-modes.md) (an instance can leave the assistant free) · Date: 2026-12-05

## Context
The agent must act (read data, change it, act on outside services) without ever doing more than the
user allows. It has to recover from crashes without repeating side effects, stop when it makes no
progress, and let the user pause, resume, steer or stop the work at any time. Language models are
not trustworthy policy enforcers: they can be manipulated by content they read (prompt injection).
So every guarantee has to sit outside the model.

## Decision

### Tools
- A tool declares a name (`[a-z0-9_]{1,64}`), a JSON Schema for its arguments, a timeout, an
  **effect** (`read`, `write` inside Bragnan, `external` outside) and a **risk** (`low`, `sensitive`,
  `critical`).
- Before every call the arguments are validated against the schema. The model gets the errors back
  and may correct itself.
- Calls run with their timeout and with cancellation (stop, kill switch).
- The registry is the allow-list: unknown tools are refused. Registration refuses any tool whose name
  suggests it could change permissions (`policy`, `permission`, `approval`, `grant`, `halt`). There
  is no code path from a tool to the policy tables.

### Policy (deny by default)
- Each call is decided in this order:
  1. The instance kill switch (administrators) or the user's own kill switch refuses everything.
  2. The user's rule for the tool applies: `deny` blocks, `ask` always asks, `allow` runs.
  3. Without a rule, the risk decides: `low` runs, `sensitive` asks.
  4. `critical` tools ask every time, whatever the rule. An `allow` rule for them is refused at
     write time.
- Rules are written only by the signed-in user: in Settings → Permissions, or by answering an
  approval with "for 24 hours" (a rule with an expiry) or "always". Rules can be bounded by expiry
  and by number of uses, and are revoked rather than deleted (audit trail).
- When the policy says "ask", the run parks in `waiting_user` and an approval is created. The
  approval shows a redacted, length-bounded summary of the call, and `approval.requested` is
  emitted.
- The user's answer re-queues the run. An expiry job (24 h) also re-queues it, so a run never hangs.
- A declined or expired call is given back to the model as a refusal, never retried.

### Idempotency and recovery
- The step key is `(run_id, tool_call_id)` (unique). Colliding provider call ids get a turn
  suffix.
- A finished call stores its result on the step. Replaying a turn after a crash reuses the stored
  result instead of calling again.
- `external` calls get the idempotency key `run_id:call_id` to pass to the outside system.
- When a worker dies during a call:
  - `read` calls are simply re-run.
  - Other calls first try `Tool::reconcile`.
  - Otherwise the step becomes `uncertain`. The model is told the outcome is unknown, and the call
    is never retried automatically.
- The conversation the model sees (`run_turns`) is checkpointed after every model turn and every
  result, so a resumed run continues exactly where it stopped.

### The loop
- Simple requests take a fast path: one model call, no plan.
- Multi-step work may use the internal `update_plan` tool. It emits `plan.updated`, which the client
  shows as a checklist.
- Stop rules, each recorded as `stop_reason`:
  - 12 model turns
  - 40 tool calls
  - the same call (name and arguments) 3 times
  - 3 consecutive failures
  - a token budget of 400k
- When a rule stops the loop, the model is asked once, without tools, for an honest summary of what
  was and wasn't done. The budget stop skips that call.
- User controls:
  - **Pause** works at the next checkpoint (immediately for a queued run).
  - **Resume** re-queues the run.
  - **Steer** adds a user instruction to the transcript, read before the next model call.
  - **Stop** cancels; queued, paused and waiting runs stop at once.
- **Delegation** (internal `delegate` tool) runs a helper on a child run, at most one level deep
  and three times per run.
  - The helper gets the intersection of the requested tools and the parent's tools, under the same
    user's policy, so a helper never has more permissions than its parent.
  - The helper cannot ask for approval: calls that would ask are refused.
  - Stopping the parent stops the helper.

## Consequences
- Permissions are enforced in code and in the database (RLS on `tool_policies` and `approvals`), not
  by the model. Prompt injection can make the agent *try* something, never succeed without the
  user's consent.
- Modules add capabilities by registering tools with an honest effect and risk. Reviewers check
  these declarations like they check SQL.
- Tool output is bounded (16k characters) before it reaches the model.
- Approval summaries are redacted with the same rules as logs.
- Event streams are sent with `Cache-Control: no-store, no-transform` so compressing proxies deliver
  them live.
