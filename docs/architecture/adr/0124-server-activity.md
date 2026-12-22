# ADR-0124: What the server works on, and what it uses

- Status: accepted
- Date: 2026-12-22

## Context

A deep research that never ended held a worker for ten hours. Every other person's request stayed at "understanding", and
nobody could see why: the queue was only counted in Health, a request was only seen by its owner, and the way out was a
terminal on the server. Whoever runs an instance had no answer to "what is it doing?", "what fills the memory?" and "how
do I stop that?".

## Decision

**One list of the work** (`GET /admin/work`): the jobs of the queue, the requests, the browsers of the assistant and
what the manager does, whoever they are for. It says what kind of work it is, for whom, since when, and how many tries it had. It
never says what is in it: no question, no file name, no payload. The capability is `server`, which already gives the
server's screens; a new one would have been given to the same people.

**Each can be stopped** (`POST /admin/work/{source}/{id}/stop`), and the stop is in the audit log. A request stops as its
owner would stop it, and the owner is told that an administrator did it. A job becomes `cancelled`, a state it never comes back from; its
worker is told at once through PostgreSQL (`bragnan_jobs_stopped`), and by its next heartbeat if that message is lost.
A handler that does not listen is dropped after the grace period, so that a stop always frees the place. What the manager does is never
cut: half an update is worse than a slow one.

**The usual time of each kind** is in `contracts/server-work.json`, one line per kind of job, which a test compares with
the sources. Past twice that time, or ready for ten minutes without a place to run, work is late. Those who run the server get a
notice in the corner of any screen, one for all when there are several, with **Stop** and the list. Nothing is stopped by itself: a long job
may be right. A person whose own request is late can tell the administrators, once per request.

**What the machine uses** (`GET /admin/server/use`) is read by the manager, which already holds the Docker socket: processor, memory,
disk, graphics cards, and the part of each container. Without a manager, the API reads the machine it runs on, and the
screen says that containers are not known. It is read only while somebody looks, at most every two seconds, and kept
nowhere: this is not a monitoring system, and Prometheus already has `/metrics`.

## Consequences

- An administrator sees that a person has a request under way, and may stop it. They could already do both from the server.
- `jobs.started_at` is new: a job that ran during the update counts from its last sign of life.
- A new kind of job needs its line in the contract and its name in the catalogs, or the tests fail.
- Dropping a handler that does not listen may leave its work half done, as a power cut would; handlers were already written for that.
