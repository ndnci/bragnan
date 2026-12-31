# The API

Everything the web app does goes through the same HTTP API, so a script can do it too.

- Base path: `/api/v1` on your instance, e.g. `https://bragnan.example.org/api/v1`.
- The full OpenAPI 3.1 document is served by every instance at `/api/openapi.json`. The
  [endpoint list](api-endpoints.md) on this site is generated from it.
- Bodies are JSON. Times are RFC 3339 in UTC, identifiers are UUIDs.

## Signing in

**Personal API tokens** are for scripts. Create one in **My Bragnan → Devices → API tokens**. It is shown
once, starts with `bgk_`, and is sent as a bearer token:

```sh
curl -fsS -H "Authorization: Bearer $BRAGNAN_TOKEN" https://bragnan.example.org/api/v1/me
```

A token acts as you, within your permissions. Revoke it from the same screen, or with
`DELETE /api/v1/me/tokens/{id}`.

**Devices** (the phone app, the browser extension) pair with the instance and get their own
tokens, refreshed on their own: see [Phone app](../operations/mobile.md) and
[Browser extension](../operations/extension.md).

**The browser** uses the `bragnan_session` cookie. Requests that change something (any method
other than `GET`, `HEAD` or `OPTIONS`) must also send the value of the `bragnan_csrf` cookie in
the `x-csrf-token` header. Requests with a bearer token don't need it.

## Errors

Failures are RFC 9457 problem documents, with a stable `code` to act on and, for invalid input,
the fields at fault:

```json
{
  "type": "https://bragnan.dev/problems/validation_failed",
  "title": "Validation failed",
  "status": 422,
  "code": "validation_failed",
  "fields": [{ "field": "text", "code": "required" }]
}
```

`401` means the session or token is missing or expired; `403` that you may not do this; `429`
that you are going too fast (wait for the time in `Retry-After`).

## Asking the assistant

A request to the assistant is a **run**. Start one, then follow its events:

```sh
curl -fsS -X POST -H "Authorization: Bearer $BRAGNAN_TOKEN" \
  -H 'content-type: application/json' \
  -d '{"text":"What is on my calendar tomorrow?"}' \
  https://bragnan.example.org/api/v1/runs
```

The body takes `text`, and optionally `conversation_id` to continue a conversation, `new_topic`
to start a new one, `context_id` to work in a given context, and `attachments` (file ids, at
most 10). The answer gives the run's id.

Events arrive over Server-Sent Events:

```sh
curl -fsSN -H "Authorization: Bearer $BRAGNAN_TOKEN" \
  https://bragnan.example.org/api/v1/runs/$RUN_ID/events/stream
```

Each persisted event has an `id` (its sequence number in the run) and an event name such as
`run.status`, `step.created`, `step.updated`, `message.created` or `approval.requested`. To resume after a disconnection, send the last id you saw in
`Last-Event-ID` (or `?after=`): the server replays what you missed from the database. The text
of the answer also streams as `message.delta` events, which have no id: `text` is a piece to add, or, with
`"whole": true`, all of the answer so far, sent when you come in the middle of it. When an action follows, what was written was not the answer: a `run.aloud`
event with `"kind": "said"` holds it, and you empty the answer. What the model thinks comes the same way, in pieces as `thought.delta`, then whole in a
`run.aloud` event with `"kind": "thought"`.

With `"check": true` in the request, the answer is checked before it is given. Its drafts are not streamed: `run.check` events say where the check is
(`listing`, `writing`, `checking`, `correcting`, then `done`, or `unavailable` when no model could check), with the points drawn from the request and whether each
one `holds`. The answer then comes whole, in `message.created`.
`GET /api/v1/runs/{id}/events` returns the same events as pages, without streaming. The protocol
is described in [ADR-0005](../architecture/adr/0005-run-event-protocol.md).

A run that needs your approval waits with the status `waiting_user`; approve or refuse it in the
app or with `GET /api/v1/approvals` and `POST /api/v1/approvals/{id}/decide`. `POST /api/v1/runs/{id}/cancel`, `/pause`, `/resume`
and `/steer` control it while it runs.

With `"accept_all": true` in the request, what the run would ask is accepted beforehand, in this conversation and until you take it back with
`PUT /api/v1/runs/{id}/accept-all` and `{"accept_all": false}`. A few things [still ask](../guide/accept-everything.md#what-it-still-asks).

With `"fast": true`, the run gives a [fast answer](../guide/fast-mode.md). `PATCH /api/v1/runs/{id}/limits` with `{"fast": true}` asks the same of a run at work, or of one that waits
at a limit of the instance: it answers with what it has. A deep research or a goal asked in the same request goes first.

`GET /api/v1/runs/board` gives the cards shown beside the sphere: one per topic, with the state of its
request, its steps and its title. `/runs/board/stream` sends the whole list again, as a `board`
event, each time it changes; it ends after ten minutes, so connect again to go on. Its `changed` events name what
else changed for you, without its content: `{"inbox": [], "tables": ["<id>"]}`. The names are `inbox`, `automations`,
`computers`, `people`, `tables`, `comments` (with the ids of the files), and `all` when some may have been missed: read again what you show, instead of asking at intervals.

## The TypeScript SDK

`@bragnan/sdk`, in `packages/sdk`, is a typed client generated from the OpenAPI document; the web
app, the phone app and the extension all use it.

```ts
import { createBragnanClient, unwrap, ApiError } from "@bragnan/sdk";

const api = createBragnanClient({
  baseUrl: "https://bragnan.example.org",
  token: () => process.env.BRAGNAN_TOKEN,
});

try {
  const me = await unwrap(api.GET("/api/v1/me"));
  const run = await unwrap(api.POST("/api/v1/runs", { body: { text: "Summarise my inbox" } }));
  console.log(me, run);
} catch (error) {
  if (error instanceof ApiError) console.error(error.status, error.code, error.fields);
}
```

Paths, bodies and answers are checked by the compiler. `unwrap` returns the data or throws an
`ApiError` carrying the problem's `status`, `code` and `fields`. In a browser on the same origin,
leave out `token`: the client then sends cookies and the CSRF header itself.

## Stability

The `/api/v1` paths keep their meaning within version 1: new fields and endpoints may be added,
nothing is removed or changed in a way that breaks clients. Changes are listed in the
[changelog](changelog.md); other versioned formats are listed in
[Protocols and versions](protocols.md).
