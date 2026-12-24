# ADR-0133: The limits of the code sandbox are set in the app, and follow the server until then

- Status: accepted
- Date: 2026-12-23
- Amends: [ADR-0025](0025-code-sandbox.md), [ADR-0083](0083-settings-of-the-instance-in-the-app.md), [ADR-0091](0091-features-on-request.md)

## Context

How many programs run at the same time, how much memory a workshop takes and twelve other limits of the sandbox
were variables of its controller. An administrator who saw "the sandbox is busy" had to connect to the server, edit a
file and start the controller again. Since ADR-0091 the limits left empty follow the server's memory and processors,
but Compose filled seven of them with a fixed number, and no screen said what the server would have chosen.

ADR-0083 kept the whole sandbox in the environment because it decides what is trusted to run on the machine. A
number of places or an amount of memory decides nothing of the kind: the worst it does is to slow the server down.

## Decision

- **Fourteen limits are settings of the instance**, in three units of the catalog: `sandbox_programs`,
  `sandbox_workshops` and `sandbox_builds`. Their names, variables and bounds are one list,
  `bragnan_core::sandbox_limits`, read by the controller, the configuration and the settings; a test compares it with
  the catalog. The terminal and the assistant change them like any other setting.
- **What isolates stays on the server**: gVisor, the images, the engine's socket, the token, the sites the controller
  allows and the private network. No account of the app changes them.
- **A limit is worth, in this order**: what the environment of the controller sets; what an administrator chose in the
  app; what follows the server. A variable that holds exactly what the server recommends counts as not set, as
  older Compose files passed one for each. Compose no longer fills any.
- **The controller has no database: the worker brings it the limits** with `PUT /v1/limits`, when a setting changes and
  every minute, because a controller that starts again has forgotten them. The request is the whole list, and doing
  it again changes nothing. The API does the same right after a change, so that the screen already tells the
  truth. A controller of an earlier version answers 404: its screen shows no limits.
- **A change applies to what starts next.** Nothing open is stopped. With fewer places, those taken are given up as
  they come back, and nothing new starts before their number is right.
- **The recommendation is always on the screen**, with the bounds, whether a limit is set by hand or not. When
  everything open at once would take more than three quarters of the server's memory, the field says so; it is not
  refused, since the administrator may know that it never happens.
- **When the server changes under a limit set by hand**, administrators are told once. What the server recommended is
  kept in `instance_settings.sandbox_advice`; a difference under a tenth is the same server after a restart.

## Consequences

- A larger server is used without touching a file, and a smaller one is protected by the same recommendation.
- An installation whose environment sets a limit keeps it, and the app says where it is set.
- **The memory of Bragnan's own services** is in Administration → Server. Changing it recreates a container, which only
  the manager can do: it has one more closed action, `memory`, with a service of a fixed list and a number between what
  that service starts with and what the machine has. `install.sh memory` writes the one variable `compose.yml` reads,
  recreates that service alone, and puts the previous value back when it does not run. Where there is no manager, the
  screen gives the command; on a platform, the platform sets it. The assistant finds the screen and never changes it.

## Alternatives considered

- *Give the controller access to the database*: it is the only process with the engine's socket, and the less it
  reaches, the better.
- *Restart the controller with a new environment through the manager*: it would close every program and workshop, and
  would not work on installations without the manager.
- *Refuse what is above the recommendation*: people with a server of their own know what else runs on it.
