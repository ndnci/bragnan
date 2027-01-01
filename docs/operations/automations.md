# Automations

Automations are routines that run without anyone asking each time. People ask for them in the
chat: the assistant writes a small program that checks by itself, and the person approves it.
A request sent to the assistant on a schedule can still be written by hand in the Automations
panel. Design: ADR-0014, ADR-0066, ADR-0166 and ADR-0194.

## What the operator runs

The **worker** runs everything. Its `automations.tick` job runs every minute and does four things:

- queues due occurrences;
- matches task events;
- executes queued runs;
- records the outcome of the agent runs those runs started.

A second job, `mcp.events`, also runs every minute. It asks the connected services (MCP) that automations follow what
happened there, when their time has come: up to 60 services a minute, 6 at a time. It logs how many runs it started, never what a
service said. One that fails is tried again after 5 minutes, then later and later, for about three days; the automation is then paused
and its owner told. See [MCP](mcp.md).

No extra configuration is needed. With several worker replicas, each minute still runs one tick,
and each occurrence runs once.

Things to know:

- **Downtime.** When the worker comes back, each automation applies its own catch-up policy:
  - skip the missed occurrences, and record them as `missed`;
  - run the latest missed occurrence once;
  - run every missed occurrence, up to 10.
- **Clock.** Occurrences are computed in each automation's IANA time zone. The server's own time
  zone does not matter, but its clock must be right: webhook signatures are refused when the
  sender's clock and the server's differ by more than 5 minutes.
- **Limits.**
  - At most 60 runs per automation per hour.
  - At most 200 automations per person.
  - An optional monthly budget per automation for agent runs. A person is told once a month when
    one is reached.
- **Logs.** Each tick that did something logs counts (`queued`, `started`, `succeeded`,
  `skipped`, `retried`, `failed`). These lines never include prompts, payloads or secrets.

## Webhooks

A service that calls Bragnan starts a webhook automation. What people do on the screen is in the guide,
[Webhooks](../guide/webhooks.md); this is what matters to those who run the server.

- The address is `https://<your instance>/api/v1/hooks/<automation id>`, with the secret after it for a service that signs
  nothing. It must be reachable by the service: if the instance is not public, let only `/api/v1/hooks/` through your reverse
  proxy.
- A reverse proxy often logs the addresses it is asked for. Bragnan leaves the secret out of its own logs; leave `/api/v1/hooks/`
  out of those of the proxy, or read them as you would read a password.
- Secrets are stored encrypted by the vault, and key rotation re-wraps them like every other sealed value.
- The clock of the server must be right: a signature that says its time is refused beyond 5 minutes.

| Answer | Meaning |
| --- | --- |
| `202` | Accepted: a run is queued. Also for a call that already arrived and for GitHub's check of the address, which start nothing. |
| `401` | Nothing proves where the call comes from, or the automation is unknown, paused or not a webhook. All look the same to the caller; the owner reads the reason on the automation. |
| `409` | This exact call was already received, from a program that signs Bragnan's own way. |
| `413` | The body is over 256 KiB. |
| `429` | The automation already started 60 times in the last hour. |

The body reaches the agent as quoted data, never as instructions. JSON stays JSON, a form becomes an object, and anything else is
kept as text; the agent reads the first 16 000 characters.

## Programs

A program automation runs a small Python or Node.js program written by the assistant, in the code
sandbox, without a model ([ADR-0066](../architecture/adr/0066-automation-programs.md)).

- **It needs the code sandbox.** Without it the assistant is not offered the program tools, and a
  program automation's runs fail with "no code sandbox on this instance". A program
  that lists sites also needs the sandbox's internet access (an administrator's switch,
  ADR-0045); it then reaches only the sites its approved version lists and the instance allows.
- **Nothing runs before the owner approves it.** Each new version waits for the owner's approval
  in the chat or on the automation's screen; the approved version keeps running until then. The owner may
  answer "Always, for this automation": the next versions are then tested, and run once their test passed, as long as they reach
  no other site, wake the assistant no more often, for the same request, and hold no wider permission. It is taken
  back on the automation's screen or with `bragnan automations always <automation> off` (ADR-0187).
  Approvals and refusals are in the audit log (`automation.script.approve`,
  `automation.script.reject`).
- **Beside the workshop.** A program that needs installed software, files that stay or more than a minute runs beside its
  owner's [workshop](../guide/workshop.md) instead ([ADR-0234](../architecture/adr/0234-programs-beside-the-workshop.md)): the software
  installed there is read-only for it, it keeps up to 1 GB of files of its own, and it lasts 30 minutes at most. The approval says so. The
  workshop has to be on (**Administration → Instance → Code sandbox**), and such a run takes one of the workshops that may be open at the
  same time; without a free one it waits. If the server stops while it runs, the history says so, and it is not started again before its time.
- **In Bragnan, by itself.** A program can read and fill a table, read, create and change tasks, read and write files, read the calendar and add to it,
  and call a connected API, without waking the assistant ([ADR-0290](../architecture/adr/0290-programs-use-bragnan.md)). Each of these is
  declared by the version and listed on the card the owner approves: which table, which API and which operation of it, and how many times a day for what leaves
  Bragnan. Anything else is refused. The program has no key and no address of Bragnan, and what the owner blocked in Permissions stays blocked. What each run did is a request in Activity,
  opened from the history of the automation. A test reads for real, changes nothing, and lists what the program would have done.
- **With its tests.** Once the program works, the assistant writes small checks for it, in a second file that the owner can read on the same card: the first time, the next run,
  something missing, a limit. They run without any site and with nothing of the owner's, so nobody is asked before they do. When one fails, the program is corrected; the card says how many
  passed. The next versions keep them, and **Test** runs them after the program. Without them, turn off **Code given with its tests** in **My Bragnan → Assistant**, or for everyone in
  **Features** ([ADR-0294](../architecture/adr/0294-code-given-with-its-tests.md)).
- **Limits.** At most one run every 5 minutes, 60 seconds each in the sandbox; 100 000 characters of code; 20
  sites; 16 KiB of state kept between runs; the last 4000 characters of output kept per run; at
  most 24 wakes of the assistant a day, within the automation's monthly budget; at most 5
  permissions, each 50 uses a day at most; at most 12 things used in Bragnan, 200 times in a run, and 100 times a day for what leaves it.
- **Retries.** A run whose program ran is never retried, so a program never acts twice on the
  same finding. A busy or unreachable sandbox delays the run instead.
- **Logs.** A program's runs count in the tick's line like every run; its output, state and data
  stay in the database, never in the logs.

## Finishing later

An automation that works at night can put the rest of its work off: it writes a message at two, and sends it at nine. Say it when you
ask for the automation ("never before nine"), and your assistant does it by itself.

- The same automation takes its work up again at that time, within 7 days, with the same permissions and the same budget. It never
  creates another automation. The same work can be put off three times in a row, and five may wait at once.
- What waits is in the history of the automation, with what is left to do, and in the calendar. **Start now** and **Cancel** are beside
  it; in a terminal, `bragnan automations later NAME start` or `cancel`. Pausing the automation cancels it.
- When a program finds something after its last wake of the day, or while the budget of the month is spent, what it found is kept, and
  Bragnan works on it as soon as it can: the next day for the daily limit. You are told once a day. Approve a version
  with a higher limit to have it at once. It is given up after 31 days.
- **Retry** on a run that failed after its program woke Bragnan asks the same thing again; the program does not run a second time.

([ADR-0282](../architecture/adr/0282-automations-finish-later.md))

## Your instructions

An automation that runs a program wakes Bragnan with a request written with the program. **Your instructions**, on the page of the automation, say how you
want that work done each time: the script to use, the tone, what must never be missing. Bragnan reads them at every wake, and they come before what the
program asks.

- **Say it in a conversation**: "for this automation, always make the cover with the script of the folder Covers". Bragnan proposes to write it there, and
  shows what your instructions were and what they become. Nothing is written before you approve.
- **Write them yourself** on that page, or with `bragnan automations rules "New songs" "Always with a cover"`; `--none` takes them away. No new version of
  the program is needed.
- They give the program no site, no service and no right: only what you approved with its version does. Never write a password or a key there.

An automation without a program has its request: change that one.

## Only when something is new

An automation that asks the assistant something can speak **only when something is new**: a switch under its request, or "only tell
me when it changes" in the chat. The assistant compares what it finds with what it told the person last time. When nothing
changed, the run stays in the history as "nothing new", and nobody is told.

## Past the limits of one request

An instance limits what one request may use: steps, actions, tokens and time. A request of yours that reaches a limit waits for you. An automation has
nobody to wait for, so it **goes on by itself**, as often as **Administration, Shared models** allows ([`BRAGNAN_GO_ON_ALONE`](settings.md)): ten
times unless an administrator changed it. The morning brief does the same.

- **The budgets always stop it**: yours, the one of the instance, and the monthly budget of the automation. Each time it goes on, it may use as much
  again: give a budget to an automation whose model is expensive.
- **Turn it off** with **Go past the limits of one request**, in the settings of the automation or of the brief, or with
  `bragnan automations limits "Morning watch" stop`. The tool `change_automation` does it too, after your approval.
- **When a limit stops it all the same**, the message gives what it found, says why it stopped, and opens its request: write there to ask for the
  rest. The history of the automation says which limit it was.

An automation that fails, that spent its budget or that was put on hold says so in a sentence, in your language, in every app.

## Told in the morning brief

Several automations around the time of your morning brief make as many messages, and as many requests to pay. The brief can tell what they find instead: **one
message and one request**.

- **By themselves**: in **My Bragnan, Morning brief**, the list **Your other automations** takes those that come at the same time, or within one, two or three
  hours. At first it takes none.
- **One by one**: the button with a sunrise, on the card of an automation, puts it in the brief or takes it out. It wins over the list.
- **Bragnan proposes it** when one comes within an hour of the brief. It knows it from the times, without asking a model, and you answer once.
- **On the days the brief does not come**, or when it is paused, they come alone, at their time.
- Only those that ask the assistant something, once a day at most, and tell their answer each time. One that speaks only when something is new, or that signs
  in to a site, keeps a message of its own.

**Those of your shared spaces** can be told there too ([ADR-0274](../architecture/adr/0274-the-spaces-in-the-brief.md)). They answer everybody once, and your brief
quotes the answer, instead of one notification for each:

- **You choose the spaces**: all of them, those you join later too, only some, or none. It is the list **Your shared spaces**, under the one of your other automations,
  which says how near they have to be.
- **One by one**: **In my brief**, beside the automation in **Shared spaces, Automations**. It is for you alone, like **Tells me**, which turns one off altogether.
- **One that answers after your brief comes alone.** Bragnan does not make it earlier, because it would be earlier for everybody. A later brief tells it.
- **Nothing is lost**: when your brief is paused, fails or is late, the notification comes by itself.

In a terminal: `bragnan brief set --gathers one_hour`, and `bragnan automations brief "Morning news" in`, `out` or `auto`. For the
spaces: `bragnan brief set --spaces all`, `none` or their names, and `bragnan spaces automations <space> --brief "Club calendar" in`. The decision is
[ADR-0250](../architecture/adr/0250-automations-told-in-the-brief.md).

## Rules on words

An automation can start when its owner writes certain words to the assistant: "when I speak of the visa, remind me of the photos".

- Up to 20 words or short phrases, of 60 characters each. One of them is enough. Capitals and accents do not count; a
  plural is another word, to add beside the first.
- No model reads the messages for it, so a rule that waits costs nothing.
- Only what the person writes counts, in the app or in a chat app: not what an automation, a goal or the assistant writes, and
  nothing in private mode. The run keeps the word that was found, not the message.
- Once a day at most, unless **Once a day at most** is turned off.

## Automations that improve

Bragnan looks after the automations of each person ([ADR-0194](../architecture/adr/0194-automations-looked-after.md)):

- **After 5 answers** since its last change, one short request to the person's model looks at what an automation gave them. It may propose
  to tell only what is new, to run less often, or a clearer request.
- **After 3 failures in a row**, or once Bragnan paused it, a program gets a corrected version. It keeps the sites, the permissions
  and the wakes of the one before. When an automation puts its tasks in a list that was deleted, Bragnan proposes the
  inbox instead.

**Nothing changes before the person accepts**: on the automation's screen, or with `bragnan automations approve` in a
[terminal](../guide/terminal.md). A program repaired this way waits too when
the next versions run without asking: nobody asked for it. Changing the automation by hand withdraws what was proposed. Accepting a repair starts again an
automation that Bragnan had paused.

The same automation is looked over once for one series of failures, at most every 14 days for its answers, and not for 90 days
after a refusal. Each look counts in the person's budget. The job is `automations.care`, every hour; it waits while the server
suffers.

Each person turns it off in **My Bragnan → Assistant**; an administrator, for everyone, in **Administration → Features**
(`BRAGNAN_FEATURE_AUTOMATION_CARE`). The two choices above, only what is new and words, work without it.

## Sign-ins

An automation that runs while nobody watches would wait at each sign-in for an approval. On its
screen, **Sign-ins it may use** lists the saved logins it may fill in without asking, each on its
own site (the login's saved address or a subdomain of it). Only the automation's owner adds or
removes them; the assistant cannot. Everything else the automation does still follows the
owner's permissions ([ADR-0043](../architecture/adr/0043-automation-sign-ins.md)).

## Data kept

- **Run history.** Runs are kept with their automation and deleted with it, with a program's
  output (cut) and how it ended.
- **Programs.** Every version, the state kept between runs, and the record of each permission
  used are deleted with their automation.
- **Proposed changes.** What Bragnan proposed for an automation, and the answer, are deleted with it.
- **Sign-ins.** Each is deleted with its automation or its saved login.
- **Event outbox.** `app_events` rows are deleted 7 days after they are processed.
- **Webhook replay digests.** These are kept for 10 minutes.

See [data retention](../security/data-retention.md).
