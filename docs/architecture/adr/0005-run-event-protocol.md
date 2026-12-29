# ADR-0005 — Typed run/step/event protocol streamed over SSE

Status: Accepted · Date: 2026-12-04

## Decision
- A **run** is one unit of agent work (request → interpretation → context/model selection → optional plan → actions →
  observations → verification → result). A run has **steps**; steps may have a parent (delegation/branches).
- Every state change is an append-only **event** row: `run_id, step_id, parent_step_id, seq (per run, gapless),
  kind, status, started_at, ended_at, tool, model, usage (tokens/cost), artifacts, public_summary, actor, authorization_ref`.
  Plans, actions, factual summaries and decisions are kept. What the model thinks is too since [ADR-0236](0236-the-work-before-the-answer.md),
  when its provider gives it.
- Step status: `pending | running | waiting_user | paused | succeeded | failed | cancelled | uncertain`.
  `uncertain` marks an external side effect whose outcome is unknown (crash mid-call); it requires reconciliation
  or human confirmation and is **never** blindly retried.
- Clients subscribe via SSE `GET /api/v1/runs/{id}/events` with `Last-Event-ID` = seq for resume. Events are
  persisted first, then notified via `pg_notify`, so reconnection replays from the database.
- Token streaming is a separate ephemeral channel; we never create one canvas node per token. Since
  2026-12-22 the pieces of the answer being written are kept until it is a message (`run_writing`, an unlogged
  table), each with its place: who comes in the middle of it is given all of it so far, then each piece
  once.
