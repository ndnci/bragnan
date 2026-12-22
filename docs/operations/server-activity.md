# Server activity

**Administration → Server activity** answers two questions: what is the server doing, and what uses the machine.
It is for people whose role has the **Server** right.

## What uses the machine

Processor, memory, disk and, when there are some, graphics cards, read again every two seconds while the screen is open.
**What uses the most** lists the containers, the greediest first. Nothing is kept: for graphs over time, use
[the metrics](health.md#metrics).

The containers are read by the [manager](manager.md). Without it, only the machine itself is shown.

## Work in progress

One line for each thing under way, waiting, planned, or given up in the last day:

| Column | What it says |
|---|---|
| What | The kind of work: a request, a deep research, a scan, a backup… Never what is in it |
| For | The person it is for, when there is one |
| State | Running, waiting for its turn, planned for later, or given up |
| For how long | Since when it is in that state, and how long that kind of work usually takes |

Search, filter by state or person, or show only what takes longer than expected.

**Stop** asks first, then ends it:

- **A request** stops as if its owner had stopped it. They are told that an administrator did it.
- **A job of the server** is cancelled and is not tried again. If it does not answer, it is cut after a short delay, and its place is free.
- **A browser** closes. The request goes on without it.
- **What the manager does** (an update, a backup, a part being installed) cannot be stopped: half an update is worse than a
  slow one.

Each stop is in the audit log.

## Told when something drags on

Each kind of work has a usual time (`contracts/server-work.json`). Past twice that, or when something has been ready for ten
minutes without a place to run, a notice appears in the corner for the people who run the server, with **Stop** and
**See**. Nothing is ever stopped by itself.

Anyone whose own request takes that long finds **Tell an administrator** in its bubble. It sends one notification for
that request, with their name and nothing of what they asked.

## In the terminal

```bash
bragnan admin work               # what the server works on
bragnan admin work --late        # only what takes longer than expected
bragnan admin work --stop <ID>   # stop one
```

If no screen answers any more, on the server itself: `docker restart bragnan-worker-1`. What was under way goes on from its
last point.
