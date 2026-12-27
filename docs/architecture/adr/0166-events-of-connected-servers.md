# ADR-0166: What happens in connected servers

- Status: Accepted
- Date: 2026-12-25
- Relates to: ADR-0014 (automations), ADR-0039 (outside content), ADR-0127 (never exhaust the host), ADR-0164 (MCP
  without a handshake), requirements C-003 and T-002

## Context

An automation starts on a schedule, on something in Bragnan (a task, a GitHub delivery) or on a webhook. For anything else
somebody has to write a program that looks again and again, or give another service the address of a webhook.

The extension MCP Events (`io.modelcontextprotocol/events`, in beta since October 2026) lets a server say what can happen in it, what
each event wants to know, and how it tells: asked (`events/poll`), over a connection that stays open (`events/stream`), or
sent to an address (`events/subscribe`). A server offers one or more of the three.

## Decision

1. **An automation can follow an event of a connected server**: `event_kind = 'mcp.event'`, with the server, the event and its
   arguments in `event_filter`. The person chooses them from what the server announces, with a form made from its schema; the
   assistant reads the same list with a tool of its own (`list_service_events`) before it proposes the automation.
2. **Bragnan asks; it is never called.** Only `events/poll` is used. An instance at home has no address to give, and a connection
   kept open for each automation costs memory whether or not something happens. An event that a server only sends is shown
   with that reason and cannot be chosen.
3. **Between once a minute and once a day**, whatever the server recommends, and at most four answers in a row when it has
   more to say. A job of its own does it, so that a slow server delays no other automation.
4. **From now on, once for each event.** The first request asks for the present. The server's own identifier makes each event start its
   automation once, whatever is told twice. Pausing forgets the place: what happens meanwhile is not caught up, as for schedules. When
   the server says that it lost some, the history shows a missed start.
5. **What an event says is outside content** (ADR-0039) from the first step of the run: somebody else wrote it. It is given to
   the assistant as data, cut when it is long, and never as the person's words.
6. **A server that fails is left alone in the end** (ADR-0127): asked again after five minutes, then later and later, for about three
   days. The automation is then paused and its owner told once. Its screen says why at the first failure. Resuming, or
   changing it, starts over.
7. **Programs have no events.** A server that runs as a program is started for each call (ADR-0027); starting a container each
   minute to ask whether something happened is what ADR-0127 forbids.

## Consequences

- An event is known up to a minute after it happened, or later if the server wishes. What has to be immediate still has webhooks.
- The extension is in beta: its names may change. A server that no longer understands is shown as such, and nothing else breaks.
- What each automation follows is not in backups, as for any connection to another service: after one is put back, it follows its event again from
  that moment.
