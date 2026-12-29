# ADR-0060: A living home screen and two spaces

Status: Accepted · Date: 2026-12-17

## Context
The home screen carried a logo, slogans, a theme button, a guide button, a gear and an idle status
line around the sphere, and said nothing about the person it belongs to. Settings were split
between three places (Your account, Settings, Administration) whose names did not say who a change
affects: an administrator setting a shared price and a member choosing their voice used the same
pages.

## Decision
- **The home screen is the sphere, a greeting and the composer.** Places are reached from the
  sphere and from the avatar; both lists come from `lib/menu.ts`, so they are always the same.
- **What Bragnan knows is the background.** Topics, people and documents from
  `GET /api/v1/memory/graph` are planets around the sphere, with thin threads between those that
  are linked. A planet's place, colour and texture are computed from its id alone: it is at the
  same place on every visit and device, whatever is added around it. Sending sends a pulse to the
  sphere, what a run recalls lights up (`memory.used` names it), and a new topic is born from the
  sphere. Planets carry no names on this screen, so it can be shown to others:
  the name of one appears only while the mouse is on it.
- **One scene.** The sphere and the universe share one WebGL canvas. Reduced motion draws it once
  and keeps it still; without WebGL a drawn sphere replaces it and everything stays usable. The
  scene stops when the page is hidden or a panel covers it.
- **Two spaces, named by who is affected.** *My Bragnan* holds what is yours, *Administration* what
  applies to everyone on the instance; each page says so next to its title. Section ids do not
  change: links, notifications and the agent's tools use them.
- **Nothing is in both.** Shared providers, limits for everyone, prices of shared models, the
  currency and the voice models of the server are in Administration only. My Bragnan lists what is
  lent to you without its controls. The setup assistant is the exception: an administrator's first
  visit manages shared models in its models step.

## Consequences
- A new section declares its space in `lib/settingsTabs.ts`; a test keeps the settings the agent
  knows (`settings_catalog.rs`) and the places it can show (`tools/show.rs`) equal to it.
- The graph is loaded with the home screen. It is capped by the server and cached; the scene never
  blocks the composer.
- Documentation and messages say "My Bragnan → …" or "Administration → …". Earlier ADRs keep the
  names of their time.
