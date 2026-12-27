# ADR-0209: The sandbox on other machines

- Status: Accepted (2026-12-26)
- Completes: [ADR-0025](0025-code-sandbox.md) (the controller), [ADR-0133](0133-sandbox-limits-in-the-app.md) (limits), [ADR-0127](0127-never-exhaust-the-host.md) (never exhaust the host)
- Uses: ADR-0083 (settings in the app), [ADR-0137](0137-ways-out.md) (ways out)

## Context

The sandbox takes more memory than the rest of Bragnan: a browser is a few hundred megabytes, an app being built more than a gigabyte. On a small server it waits its turn or gives way.
Some servers cannot have it at all (no gVisor, no Docker for the person). People often have another computer that could do it.

The controller already speaks HTTP with a token, but in clear, on the internal network of one server.

## Decision

**The same controller, on another machine, over TLS only.** `bragnan-sandbox` listens on a second address when it is given a folder for its identity. Nothing else is installed there: no database, no
key of the vault, no account. It never calls Bragnan.

**A machine makes a code, an administrator pastes it.** The code holds its name, its address, a token and its certificate. The certificate is made by the machine itself, and the instance believes that
one alone at that address: no domain, no authority and no renewal are needed, and an address taken over by somebody else opens nothing. Trusting the certificate at first sight was refused, since the first
connection is the one to attack. Certificates for both sides were refused too: a token over a channel that is proven says the same with one file less.

**Without the token, nothing is said**, not even the health that the controller tells its neighbours on the internal network.

**The other machines first, in the order of the list, then this server.** They are there to spare it. Bragnan asks one that says it can do it (the browser is there, network is allowed, its engine starts), and goes on to the
following when it is full, off or refuses. What a machine said of itself is believed for ten seconds; one that did not answer is left alone for a minute.

**Only what did not start is asked elsewhere.** A connection that was refused, a machine that is full or whose engine does not start: nothing ran. A connection cut later may have started the program, which may have sent
an email: it fails, and the assistant says so.

**A session says its machine by its ID**: eight digits of the certificate's hash before the ID of the controller. Every process that has the ID finds the machine again, without a table to keep in step.

**Workshops stay on the main controller**: a home on a disk does not move from one request to the next. So do the limits chosen in the app, and what goes out by a tunnel of the instance, which is on its internal
network. The main controller is the one of this server, or the first machine when it has none.

**Whoever adds a machine has programs, files and pages go there.** So it takes the right to run the server and a recent sign-in or the password, the assistant can neither do nor propose it, and the screen says what
the owner of that machine can see. The codes are one sealed setting.

## Not done

- Choosing a machine by its load: the first with room is predictable, and each one says when it is full.
- Moving workshops from one machine to another.
- Updating the machines from the app: that would need a way for Bragnan to run commands on them. Running the command again does it.
