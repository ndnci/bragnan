# ADR-0030: Browser recordings

Status: Accepted · Date: 2026-12-10

## Context
The specification asks for recording modes for the assistant's browser (off, captures, full
video), a live view without persistence, quotas, compression, retention, deletion and
permissions; no recording of secret fields and no keystroke journal; recording suspended during a
sensitive sign-in, with a warning when redaction is imperfect; pictures and videos in media
storage, not in the database; and browser observability in the Activity canvas.

The browser runs in the code sandbox (ADR-0028); the person can watch it and take it over
(ADR-0029). Pages show personal data, and a recording keeps it.

## Decision

### Two modes: nothing, or a picture of each step
- **Off** (the default): nothing is kept. The live view shows the browser without persistence.
- **Captures**: after each of the assistant's steps that changes the page (opening a page, an
  action, switching tabs), the driver's `capture` command returns a JPEG of the visible page
  (quality 60, 1280×800 at most, usually 50–150 KB). It is stored in the person's Files, in the
  folder "Browser recordings" of their personal space, with provenance `browser_recording` (run,
  step, host only). The step's result points at it, so the result surface and the Activity
  canvas open it from the step.
- **No full video.** A video cannot leave out the moments that must not be kept (the person
  signing in, a password being typed) without cutting it, and it is a hundred times the size of
  the pictures that already show each step. It may come later as a separate decision.

### What is never kept
- Nothing while the person holds control of the browser: the tools do not act then, and pictures
  are only taken after the assistant's own steps.
- Nothing while a password field of the page holds something: the driver checks first and keeps
  no picture.
- No keystroke journal: neither the assistant's typed values (already only in the run's history)
  nor the person's input (ADR-0029) are recorded anywhere else.
- The settings say plainly that pictures show what the page showed, personal data included.

### Limits, retention and deletion
- At most 100 pictures per request; the person's storage quota applies as for any file.
- `browser_settings` (owner only) holds the mode and the retention (1 to 365 days, 30 by
  default). The worker's `files.purge` job deletes pictures past their owner's retention for good,
  not to the trash; their stored bytes follow through the orphan queue. *Delete all pictures* does
  the same at once. Both changes are audited (`browser.recording.updated`,
  `browser.recordings.deleted`).
- Pictures are files: only their owner sees them, unless they move or share them like any file.

## Consequences
- Recording is a deliberate choice per person, cheap enough to leave on for a week, and never
  catches the person's own sign-in.
- A page can still show private information that is not in a password field (an account number,
  messages): the warning says so; the person decides.
- Not offered: full video, recording of the live view itself, per-site recording rules.
