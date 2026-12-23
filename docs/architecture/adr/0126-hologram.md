# ADR-0126: The sphere projects what it is doing

- Status: accepted
- Date: 2026-12-22

## Context

While Bragnan works, the sphere changes colour and a bubble names the action. It is exact, and it looks the same whether a
request reads the web, writes a file or sends an email. People asked to see it at a glance.

## Decision

**A hologram above the sphere.** A cone of light leaves the top of the sphere and carries a small animated scene of the action
under way: a search and its results, an envelope that leaves, a calendar that fills. There are 31 scenes; the type of the
table (`packages/presence/src/hologram/scenes.ts`) wants a line for every built-in tool, `null` for what is only thinking, so that a new
tool cannot be forgotten. The tools of apps and MCP servers share one.

**Scenes, not recordings.** A scene knows which tool runs and nothing else: neither its arguments nor its result. Words
are drawn as strokes, never as text. There are two exceptions, both the person's own: the page its browser shows, and the picture it has
just made. In a private request the pages are not projected.

**Drawn by the device.** Scenes are shapes on a 2D canvas (640 by 400, 24 pictures a second, fewer on a computer that cannot
follow). The 3D scene that draws the sphere uses that canvas as a texture, in two meshes: the sheet, bent and crossed by lines, and the
cone. Videos and models of a scene were ruled out: megabytes to download, one colour theme each, and nothing that follows the
action. Nothing is asked of the server, except the pages of the browser: `GET /runs/{id}/browser/frames?glance=true` gives a picture every
two seconds at most, only while the page is in front, and does not keep the browser open.

**Slower than what happens.** Actions last from a tenth of a second to minutes. A scene stays 2.6 seconds at least, then goes to the newest
action; between two actions it stays four seconds, since the assistant thinks and goes on. Several at once: the newest in front,
two more behind.

**It takes the empty room.** A request sits at the bottom of the page, so its place above the sphere is free: nothing under it moves. On a small
screen the sphere gives it some of its size; in a very low window there is no hologram.

**A button.** Hovering names the action and what it does; a click opens the real place: the live browser, the helpers, the file or the task it made,
its screen, or the details of the request.

**On, and one switch to turn it off** (`preferences.hologram`), in **My Bragnan**, in the terminal and by asking the assistant. For
who asked for less motion, or without WebGL, the most telling moment of the scene is shown, still, with its light.

**By day, matter rather than light** (added 2026-12-23). What makes the dark page is light: glows, stars, planets lit by the
sphere. On a white page the same light is pale and dirty. The light page is therefore a morning sky, on which the sphere keeps
the colours of its night, and the planets are matter: plain colours, a reflection, a shadow. Both are one scene with two sets of
numbers (`palettes`, `packages/presence/src/states.ts`); the sky is behind it, in the style sheet of the web app and in
`apps/mobile/src/presence/Morning.tsx`.

## Consequences

- A scene is a simulation: it does not say how far an action is, or whether it succeeds. The bubble and the steps do.
- A new tool needs a scene, or an explicit `null`, before the app compiles.
