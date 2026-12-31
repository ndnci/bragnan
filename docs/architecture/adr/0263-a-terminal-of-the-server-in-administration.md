# ADR-0263: A terminal of the server in Administration

- Status: accepted
- Date: 2026-12-30
- Completes: ADR-0063 (the manager), ADR-0262 (an install without containers)
- Uses: ADR-0238 (features of the instance), ADR-0127 (Bragnan never exhausts its server)

## Context

Whoever runs Bragnan sometimes needs a command on the server: to look at a log, to free some disk, to restart another program. They leave
Bragnan for an SSH program, which is not always at hand, least of all on a phone.

A terminal can do everything on the machine. Two rules of Bragnan stand in the way, and both stay: the core and the agent have no shell of the
host and no socket of the container engine, and what an administrator's session can do must not be the whole server. A stolen session, or a fault
in the core, would otherwise become the machine.

## Decision

- **The manager opens it, not the core.** The manager already holds the container engine (ADR-0063). The core passes on what is typed and what is shown.
- **The proof is checked by the manager alone.** Each terminal asks for a code of an authenticator app. The key is made on the server by
  `install.sh terminal on`, shown once as a QR code in that terminal, and kept in the manager's folder. The core never has it, so it cannot open a
  terminal by itself, whatever happens to it. It is not the key people sign in to Bragnan with, which the core knows.
- **Somebody on the server allows it once.** This is the one step that is not in the app. A button would mean that an administrator's session is
  enough, which is what the proof is against. The manager's jobs, a closed list, do not have this command.
- **A code opens one terminal.** It is never taken twice, and five wrong ones are a wait of fifteen minutes, counted on the disk, so that a manager
  that starts again does not forget them.
- **The feature is off** on every instance until an administrator turns it on, and it asks for the Server capability.
- **Only a person in front of a window has it**: a session of the web, the phone or the computer app. An API token, a paired program and the
  assistant have no way to it. It belongs to the session that opened it, and what that session may do is looked at again every twenty seconds.
- **It ends by itself**: after 15 minutes without typing, 60 seconds without a screen that shows it, 8 hours at most, and when the manager stops. Three
  at most at a time.
- **It is told.** Every person in charge of the server gets a notification. The audit log has who and when, and so does a file of the manager on
  the machine, which the core cannot change. What is typed and shown is written nowhere.
- **The shell is that of the owner of the install's folder**, as they have it when they connect. With containers it is started by a container that lives as
  long as it does and enters the machine (`nsenter`); without containers, by a unit of systemd.
- **The screen is xterm.js** on the web and on the phone, in the app itself. What the terminal shows comes over Server-Sent Events and what is typed goes in
  requests, like the live view of the browser: proxies that refuse WebSockets are no obstacle, and a lost connection goes on from where it was.

## Consequences

- An install without a manager (a platform template, the all-in-one image) has no terminal, and says why.
- With an engine that runs without root, a container has no hold on the machine: no terminal either.
- **What remains**: while an administrator has a terminal open, a core that somebody took over could type in it, because everything goes through the core. It
  could not open one, nor keep it after its end. Whoever does not accept that leaves the feature off.
- The key is not in the backups. A server restored elsewhere is allowed again, on that server.

## Considered

- **SSH from the core to the machine**, as for the servers people add: a key of the machine in the core's database, which is what must not be.
- **The password of the account as the proof**: the core checks it, so a core that somebody took over would say yes.
- **A passkey checked by the manager**: stronger against somebody who watches the code, but it is tied to the domain, and the manager would have to follow
  every change of it. The code works on every device, and can be replaced later without changing the rest.
- **A web terminal of its own on another port**: one more door to protect, without the accounts, the log and the notifications of Bragnan.
