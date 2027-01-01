# ADR-0066: Automations that run a program

Status: Accepted · Date: 2026-12-18 · Amends ADR-0014 · Amended by [ADR-0234](0234-programs-beside-the-workshop.md), [ADR-0290](0290-programs-use-bragnan.md)

## Context
An automation from ADR-0014 sends a prompt to the assistant on a schedule. For the things people
actually want to repeat (tell me when a PS5 can be bought, buy this when its price drops, apply
to new job offers, send an email every Wednesday) that is slow, costly and unreliable: a model
runs every quarter of an hour just to find that nothing changed. People also had to write the
prompt and the schedule in a form, which few do.

What should happen instead: the person asks in the chat, the assistant notices the request
repeats, writes a small program that checks by itself, and the program runs without a model. It
wakes the assistant only for what needs judgement. A program the assistant wrote must however
never run, reach a site or act for the person before the person has said yes, and what the
model writes must never widen its own scope (ADR-0009).

## Decision

### A new action: `script`
- A script automation runs a **program** (Python 3 or Node.js, standard library) in the code
  sandbox (ADR-0025) on its schedule, at most every 5 minutes, for 60 seconds at most. No model
  runs unless the program asks for one.
- The program reads `in/state.json` (what the last run kept) and `in/input.json` (trigger,
  scheduled time, event data), and writes `out/result.json`:
  `{state, end: nothing | notify | wake, title, message, data}`.
  - `nothing`: the run is done.
  - `notify`: the owner gets the title and message as a notification.
  - `wake`: the assistant gets the version's request (`wake_prompt`) with the program's `data`,
    framed as data, never as instructions. At most `max_wakes_per_day` times a day (24 at most,
    counted in the automation's time zone; the next ones are skipped with one notification a day)
    and within the automation's monthly budget.
- The state is kept between runs, 16 KiB at most (a database check). It is saved as soon as the
  program ends, and a run whose program ran is never retried, so a program never acts twice on
  the same finding. Program output is kept with the run, cut to its last 4000 characters.

### Versions, approved by the person
- Each change of the program is a new **version** (`automation_scripts`): language, code, the
  **sites** it may reach (exact host names, no wildcard, no address, 20 at most), a summary in
  plain words, the wake request, the wake limit and its **permissions**.
- A new version waits. Only the person approves or declines it, on screen
  (`POST /automations/{id}/script/{version}/approve` or `/reject`, audited); no tool can. The
  version already approved keeps running until then. Nothing runs before a first approval: the
  scheduler skips the automation, and Run now is refused.
- The assistant writes and changes programs with `create_automation_script` and
  `update_automation_script` (write tools: they only propose), and tries one with
  `test_automation_script` (external and sensitive: it runs code with internet access, so it
  asks unless the person allowed it). The test result is shown with the version.
- People cannot create a script automation by hand (`POST /automations` refuses it): the
  program comes from the assistant, the decision from the person. Writing a scheduled prompt by
  hand stays possible.

### What the program reaches
- A program runs with the internet only when its version lists sites and the instance allows the
  sandbox's internet access (ADR-0045). Its egress proxy then allows only the sites both the
  approved version and the instance allow (the controller narrows the proxy's rules per run);
  every request still goes through the SSRF guard. Without sites, there is no network at all.

### Permissions, limited and bound to the program
- A version may carry up to 5 **permissions**: a tool, a daily limit (50 at most) and a label,
  for example "Send a job application on jobs.example, up to 10 times a day". Today only
  `browser_act` can be granted.
- A permission lets the assistant act without asking only in a run the approved program woke,
  only on one of the version's sites (the page's current host), and only so many times a day
  (each use is recorded in `automation_permission_uses`). It never covers critical tools,
  payments (`pay` always follows the person's purchase rules, ADR-0054) or uploads, and does not
  apply in any other request. Since the woken run starts from what the program read on the web,
  that run counts as having read outside content (ADR-0039): outgoing actions other than these
  permitted browser calls still ask.

### Telling the person
- An approval the assistant waits for now sends a notification (high priority) in the person's
  language, marked read once answered or expired. Before, it only showed in the open
  conversation.
- A new program version sends one too, and the chat shows it under the reply with its sites,
  wakes, permissions, test and code, to approve or decline.
- "New automation" opens the chat with ideas to fill in ("Tell me as soon as ___ can be bought").

## Consequences
- Recurring checks cost nothing in model use; the assistant is woken with a precise request and
  the data it needs.
- The person reads and approves a program once per version, with exactly what it may reach and
  do. A version that was not approved never runs, whatever the model writes.
- A program that reaches the web reads untrusted content: its `data` is framed as data, the woken
  run treats it as outside content, and the permissions are narrow, counted and per site.
- Residual: a person can approve a program without reading it. The summary, the sites and the
  permissions are shown first, and the code is one click away.
