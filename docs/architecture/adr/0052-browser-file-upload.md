# ADR-0052: Files from Files uploaded in the browser

Status: Accepted · Date: 2026-12-14

## Context
The browser tools (ADR-0028) can open, read, click, type and download, but they cannot put a file
into a page. Many requests stop there: a job application wants a CV, an administration wants a
scan of a document, a support form wants a screenshot. The person has the file in Files; the
assistant has no way to hand it to the page, and the person has to take over the browser
(ADR-0029) for that one step.

A file leaves the instance when a page receives it. It is the most direct disclosure a browser
action can make: a click sends what the page already holds, an upload sends something of the
person's that the page never saw. The assistant also needs a way to know which file to send.

## Decision
- **`browser_act` with `action: upload`** takes `file_id`, a file of the person's Files, and puts
  it into a file field of the page open now. The field is named like other targets (`role` and
  `name`, or `text`, with `nth`); without a target, the page must have exactly one file field.
  When the target is not itself a file field (a styled "Upload" button, a label, a drop zone that
  opens the file chooser), the driver clicks it and answers the file chooser it opens. The driver
  uses Playwright's `setInputFiles` / `FileChooser.setFiles` with the bytes in memory: nothing is
  written to the browser's disk, and the page receives the file under its name in Files.
- **The file is read under the person's identity.** The agent reads the file in a transaction
  scoped to the person (row-level security, ADR-0003): a file of another person, or of a
  workspace the person is not a member of, does not exist for this call. Trashed and quarantined
  files are refused, as for a download.
- **Size cap: 10 MB.** Driver messages carry at most 4 MB (base64 in a JSON line, ADR-0028), so
  the agent sends the file in parts of 2 MB (`upload_part`), and the driver keeps them in memory
  until the `upload` command, which checks the total size and the SHA-256 the agent computed
  before using them. A new upload drops the parts of an unfinished one. 10 MB covers what forms
  accept for documents (most stop at 2 to 10 MB); a larger file is refused with a message that
  says so.
- **Bound to the site.** The agent takes the site of the page open now and sends it with the
  upload; the driver checks, right before setting the file, that the page is still on that site
  (as for a saved password, ADR-0041). A redirect in between never receives the file.
- **Asked every time.** An upload is a disclosure the person must see: the call is treated as
  critical whatever the person's rules for `browser_act` say. Tools may now raise the risk of one
  call from its arguments (`Tool::risk_for`); the executor and the MCP server use the raised risk
  for the policy decision, so an "always" rule for `browser_act` does not cover uploads, an
  approval for an upload cannot be remembered, helpers cannot upload (they cannot ask), and MCP
  clients cannot upload at all (critical tools are not exposed there). The approval names the
  file, its size and the site (`Tool::approval_note`), read from Files at the moment it is asked,
  so the person approves a named file to a named site rather than an identifier.
- **`find_files`**, a read-only, low-risk tool, lets the assistant find a file in Files by name
  (name, type, size, folder and id, at most 20), so "attach my CV" works without the person
  attaching it to the message. Files attached to a message already carry their id. File names
  are shown as data. Finding a file does not read its content.
- **Unchanged principles.** The browser still does not hide that it is automated, solve
  CAPTCHAs or get past protections (ADR-0028). An upload field behind a CAPTCHA stays the
  person's step (`browser_handover`).

## Consequences
- The assistant can fill an application form end to end, the person approving each file sent.
- The person's approval names the site the page was on when it was asked. The run waits on the
  approval, so the page only changes by itself in between (a redirect, a timer); the driver's
  site check refuses any change of site, but not a change of page on the same site.
- An opt-in recording (ADR-0030) shows the page after the upload, as for any step; the file's
  content is never stored again by the browser tools.
- Files larger than 10 MB need the person (live view and takeover cannot upload from their
  computer either: they download the file from Files and use the site directly).
