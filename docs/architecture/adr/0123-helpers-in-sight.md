# ADR-0123: The helpers of a request, in sight

- Status: accepted
- Date: 2026-12-22

## Context

A request may give parts of its work to helpers (`delegate`), up to twenty in a deep research, and more on instances
that raise the limit. Nothing on the home screen said that they were there: the request said "Delegate a
sub-task" and seemed to do nothing for minutes. Its details listed their steps in columns, which nobody reads beyond three.
Stopping one that went astray meant stopping the whole request.

## Decision

**A flame for each, around the sphere.** Up to twelve, each helper is a drop of light tied to the sphere by a thread. Its
colour and its movement say whether it works, waits, is done or has failed. Past twelve, they become one crown
with their number: the same 72 rays for thirteen helpers and for ten thousand, denser as they are more. More spheres were
ruled out: several look like several assistants, and none of them can be read. The flames are SVG drawn over the scene,
not in it: they are buttons with a name, reached with the keyboard, and cost nothing to the 3D scene. They leave
the top and the bottom free for the bubble and the text, and they stay still for who asked for less motion. On a phone,
where they are too small for a finger, their number is the button.

**A window for all of them** (`/requests/{id}/helpers`), as a network or a table, sixty at a time. The server
counts, searches, filters and sorts (`GET /runs/{id}/helpers`), and reads the steps of the page alone, so that five hundred
helpers cost what sixty do. One helper opens on the same view as any run.

**What each is for, in a few words.** `delegate` takes a `title`, in the language of the person, kept in `runs.goal`. Without
one, the first line of the task is used. The task itself stays where it was, private to the worker.

**One can be stopped alone**, with the call that stops a request (`POST /runs/{id}/cancel`). Each helper listens for its own
stop and for that of its request. The main agent is told that the person stopped that part, that it must not start it again, and
that its answer should say what is missing.

**Read every two seconds while the request works**, by the screens that show them. Helpers write to a log of their own; merging those
logs into the stream of the request would send every screen the steps of all of them to show a dot.

## Consequences

- Helpers started before this version have no goal: they are called by their number.
- The time shown is the time since a helper started, waits included.
- A model that gives a poor title gives a poor label. It is never shown as an instruction, nor given to another model.
