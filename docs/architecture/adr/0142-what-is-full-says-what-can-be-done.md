# ADR-0142: What is full says since when, and what can be done

- Status: accepted
- Date: 2026-12-24
- Amends: ADR-0127 (Bragnan never exhausts its own server), ADR-0133 (the limits of the sandbox in the app)

## Context

Bragnan has limits everywhere: programs and workshops at the same time, requests of one person, requests of the server,
storage, the size of a file. Each refused in its own words, or in none:

- a program that found no place in the sandbox failed at once with "busy", and the assistant tried again or gave up;
- a request in the queue said "I’m reading your message", whether the server was full, slow or without a worker;
- nobody was told which setting would have allowed it, nor whether the server had room for more.

## Decision

- **One description, `bragnan_core::blocks::Blocked`**: the kind of limit, how much is used, how much may be and, when it
  is known, what this server could take. It goes with the error (`Error::blocked`), the answer of the API
  (`Problem.blocked`), the step of a request and `GET /runs/{id}` (`waits`).
- **The ways out are data**, in `contracts/blocks.json`: it passes by itself, the screen where people make room, the
  setting that allows more, the screen that says more, a larger server. The server, the web, the phone and the terminal
  read the same list. The setting is proposed only when the server has room for it, and only to who may change it; the
  others are told who can.
- **A program waits for its place** instead of failing: up to 30 seconds, in short turns of two seconds. It says what it
  waits for as soon as it waits, and when it has its place. Past that, the step fails with the ways out. Only a place
  that is taken is waited for: a sandbox that does not answer is not asked again.
- **The assistant is told the same ways** and proposes the setting with its card (ADR-0140). It never changes a limit.
- **Administrators are told once** when the same limit of the server was reached three times in a day, then not for 30
  days. Health lists the limits often reached in the last seven days, with the button to change them. A limit of one
  person (their storage, their own requests) concerns nobody else and is not counted.
- **A test compares the list with the settings.** Every setting of the Limits group is in the `raise` of a kind, or in
  `silent` with the reason why nothing waits because of it. A new limit without its explanation fails the suite.

## Considered

- **A longer wait**: the tool and its request hold a place of their own meanwhile. Thirty seconds cover most programs.
- **A queue in the controller**: it would have to survive its own restart. The one who asks already asks again.
- **The model and the limits of one request** in the same list: they have their own cards, which already say what to do
  (ADR-0076, ADR-0098).

## Consequences

- The controller takes a header, `bragnan-wait`: an older one ignores it and refuses at once, and the wait still works.
- What is counted holds no name and no request: a kind, a number, a date.
