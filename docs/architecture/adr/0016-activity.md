# ADR-0016: Activity (Mission Control)

Status: Accepted · Date: 2026-12-15

## Context
The eye button opens Activity, where people see what their agent did and is doing: every run,
past or live, with its steps, its helpers, what it cost and how long it took. Runs can be long
(hundreds of steps, several helpers). The view must stay readable, work without a pointer, show
only what the run log already exposes, and never pretend progress it does not know about.

## Decision

### Data
Activity reads the run log; it adds no table.
- `GET /api/v1/activity/runs` lists the caller's top-level runs, newest first, 40 per page, with
  a `before` cursor. Filters: `active` (queued, running, paused), `attention` (waiting for an
  answer), `succeeded`, `failed` (failed or cancelled). `q` searches the request text and the
  automation name; `%` and `_` are matched literally. Each run carries its title (the start of
  the request, or the automation's name), trigger, model, steps, helpers, pending approvals,
  tokens and cost including helpers, timings, and error.
- `GET /api/v1/activity/runs/{id}` returns the run, its plan, and the steps of the run and of its
  helpers up to two levels down (at most 500, the latest kept, oldest first). Each helper is
  linked to the parent's `delegate` step that started it.
- Steps carry only their public summary (the redacted text the run log already shows), the tool,
  the model, tokens, cost and timings. Model transcripts and raw tool results stay with the
  worker. Row-level security limits both endpoints to the caller's own runs.

### Map and timeline
- The map uses React Flow with a deterministic layout computed in the client
  (`lib/activityGraph.ts`, unit tested): the run goes down the first column; each helper gets the
  next column and starts level with the step that delegated to it, joined by a dashed edge.
  Consecutive calls of the same tool are one node (`×N`); model steps are left out of the map (the
  agent thinking between actions) and stay in the timeline. Zoom, pan, controls and a minimap are
  provided; nodes cannot be moved or connected.
- The timeline lists every step in order as buttons in an ordered list; helper steps are indented
  and labelled. It is the accessible counterpart of the map and selects the same steps.
- Selecting a node or a timeline entry opens an inspector with kind, status, tool, model,
  duration, usage and what happened, for every call of a group.

### Live updates and controls
- While the run can still change, the panel follows the run's event stream (`Last-Event-ID`
  resumption is the browser's) and refreshes the graph on each event, coalesced. Helpers report on
  their own streams, so the graph is also polled every 5 s while the run is live, and the list
  every 4 s while one of its runs is. Nothing animates without an event behind it.
- Pause, resume and stop use the existing run controls; stop asks for confirmation.

## Consequences
- No extra storage or retention to manage: Activity is as long-lived as the run log.
- Very long runs show their latest 500 steps, with a note saying so.
- Following several runs at once means opening them one after the other; each opened run follows
  its own stream only while shown.
