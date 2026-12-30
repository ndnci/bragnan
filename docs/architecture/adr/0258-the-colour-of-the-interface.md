# ADR-0258: The colour of the interface

- Status: accepted
- Date: 2026-12-30
- Uses: ADR-0083 (settings of the instance in the app), ADR-0092 (preferences of a person), ADR-0111 (everything everywhere),
  ADR-0128 (the sphere drawn once for the web and the phone)

## Context

Everything in the app is violet: buttons, links, the sphere, the threads between what it knows. People asked for another colour,
and an instance for a team or a family wants its own.

## Decision

- **Ten colours, in one list** (`contracts/accents.json`): violet, blue, sky blue, teal, green, amber, orange, red, pink and grey. Not
  a free colour: most of those one can pick make words that nobody can read on one of the two themes.
- **Each has the ten shades of the violet, at the same lightness**, worked out in OKLCH. What is read on the violet is read as well on
  every other one, by day and by night; a test measures the contrast of each on every ground of the app (4.5 at least).
- **The sphere takes it too**: its body, its lines, its dust, the threads and the hologram turn to the hue of the colour, at the
  lightness they had (`packages/presence/src/tint.ts`). The planets turn with it, so that each kind keeps its distance from the others.
- **What says something keeps its colour**: done, needs care, failed, and the colours of the sphere that say what it is doing. The marks
  of services keep theirs.
- **A person chooses it for themselves** (`preferences.accent`), everywhere they are signed in. Until then they have the one of the
  instance (`instance_accent`, `BRAGNAN_ACCENT`), which is also the one of the page to sign in.
- **The page is of that colour from the start**: the browser keeps the last one in a cookie, which the server reads, and the phone keeps
  it with its own choices.
- Each colour has a name, read by screen readers and shown under the row. Mantine's `ColorPicker` with only swatches gives them their
  code for a name; the swatches are those of Mantine all the same.

## Consequences

- A person who chooses green or red has buttons in a colour that also says "done" or "failed" elsewhere. Those always come with an
  icon and words.
- The first page of the app for a computer, which connects it to an instance, stays violet: it belongs to none of the instances yet.
  The windows of an instance are of the person's colour. The widgets of the phone, which the system draws, stay violet too.

## Considered

- **A free colour, corrected to be readable**: what one picks is not what one gets, and nobody understands why.
- **Only the buttons**: a violet sphere over orange buttons looks like a mistake.
