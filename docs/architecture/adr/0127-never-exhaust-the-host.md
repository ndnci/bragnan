# ADR-0127: Bragnan never brings its own server to its knees

- Status: accepted
- Date: 2026-12-23

## Context

On 2026-12-22, Bragnan made a server of four processors and 8 GB unusable: a load of 320, a container engine that no
longer answered, database queries of several seconds. Everything else on that server suffered with it.

- The server had Ubuntu's own `runsc` package, a gVisor of July 2024. On a recent kernel it refuses every container
  that has a network namespace: `cannot run with network enabled in root network namespace`
  ([gVisor issue 10704](https://github.com/google/gvisor/issues/10704)).
- **Each refused start left a process on the server**, which takes a few percent of a processor for ever. Docker has
  removed the container, so `docker ps` does not show it.
- The controller of the sandbox tried an empty program every five minutes until one worked, and the worker asked
  for the list of the science kits, in a container, every ten minutes. Neither had an end. In eleven hours they
  left 199 processes.
- The worker was killed at its memory limit five times in a row, a minute apart. What used that memory is not
  known: nothing recorded it.

Trying again without an end was the fault, not gVisor. A review found the same shape in about ten other places.

## Decision

**The rule: Bragnan never exhausts the server it runs on. It foresees what could, stops by itself, and says why.**

### Trying again has an end

Whatever Bragnan does again by itself after a failure has a limited number of tries, a delay that grows, then stops
until something changes: somebody asks, the settings of what failed change, or a new version is installed. A restart is
not a change, since a worker that is killed again and again would start over each time. The table `tries`
(`bragnan_db::tries`) counts them. Heavy work is counted **before** it starts: a worker killed for its memory says
nothing afterwards.

| What | Tries | Then |
|---|---|---|
| The code sandbox | the program that failed, then 3 empty ones: at once, 15 minutes later, 2 hours later | off |
| An image of the sandbox | 4, up to a day apart | the option says why |
| A mailbox that refuses | 9, up to a day apart | Health, until its settings change |
| Indexing someone's memory | 9, up to a day apart; a text that fails does not stop the others | Health |
| Python for the apps, a science kit | 3 or 4, up to 6 hours apart | Health |
| A file that cannot be read for its scan | 4 | the file says so |
| A job whose worker died | 3 workers | the job is given up |
| An automation | 5 failures in a row over 6 hours, or 20 | paused, and its owner is told |

### The sandbox turns itself off

A container that the engine does not start closes a gate in the controller (`crates/sandbox/src/gate.rs`). While it is
closed, every request is refused at once and **no container is created**, whoever asks. Health shows the engine's exact
words, how many programs were left on the server, and what to do; administrators are told once. It opens again when the
engine changes (its version, its runtimes or its restart, read with a request that starts nothing), or when an
administrator asks in Health. A program that is wrong by itself, such as a command that does not exist, closes nothing.

The controller no longer exits when gVisor or its image is missing: the engine would start it again without end.

### The installer proves gVisor

`gvisor_ready` only looked at the list of runtimes, which had Ubuntu's. The installer now starts a real container with it,
once, before it turns the sandbox on and at each update. If that fails, the sandbox stays off, or stops, with the reason.

It never keeps the distribution's package. One way in was found: when gvisor.dev's source does not answer, `apt-get update`
only warns, and `apt-get install runsc` then takes the distribution's. The update now fails in that case, and the version is
asked for by name. Whether this happened on that server, or somebody installed it by hand, cannot be told any more.

### Bragnan watches its server

The worker reads the load, the memory and its pressure every 15 seconds in `/proc`, which shows the whole server to an
ordinary container (`bragnan_core::host`). After two minutes of trouble (a load of 3 for each processor, less than 5% of
the memory, or its own limit close), its **optional** jobs wait (`bragnan_queue::OPTIONAL_KINDS`: indexing, learning,
imports, images). They go on after five minutes of calm. Requests, reminders and automations are not optional. Health shows it,
and administrators are told, once a day at most. Near its limit, the worker writes in its log which jobs it runs.

**What can see the processes left behind.** The load does: that is how Bragnan notices them, whatever they are. Which
programs they are, only the server's own list of processes tells, and neither the API, the worker nor the assistant
gets it. The controller of the sandbox, which already holds the engine's socket, counts its own: after a failed
start, one container that shares the server's list of processes, with no network and no right, prints the identifiers of
the sandbox's programs, and those the engine does not know are left over. It is not started by the runtime that fails.
For anything else, Health says that Bragnan cannot see it and gives the command to run.

**Bragnan does not remove them.** That takes root on the server, which it does not have and must not have. It says so,
and that a restart of the server removes them.

## Tried on a real server

A virtual machine with the same system (Ubuntu 26.04, Linux 7.0, Docker 29.10.2, Ubuntu's `runsc`) gave the same message
word for word, and one process left for each start. With the new controller, 600 requests in a row created 4 containers,
then none; the count of what was left was exact (7). The new installer replaced the package and proved the new one in 33
seconds, and the sandbox came back by itself at its next look at the engine.

## What still has no end, on purpose

These cost one light request each, start nothing and leave nothing: asking a chat service for messages, following a
password manager, the list of versions, Health's own checks, whether the antivirus answers, whether the engine changed.

## Consequences

- A failure that would have repaired itself after the last try waits for somebody. Health lists it, with a button.
- An engine that fails once for a passing reason turns the sandbox off for the minute that the proof takes.
- The cause of the worker's memory is still open. It is now bounded (documents are read one at a time, a job that
  kills its worker is given up after the third) and will be recorded if it comes back.
- The rule is in `AGENTS.md`: a new loop goes through `tries`, or says in its code why it needs no end.
