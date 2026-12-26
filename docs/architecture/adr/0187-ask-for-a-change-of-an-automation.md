# ADR-0187: Asking for a change from an automation's screen, and approving the next ones at once

- Status: accepted
- Date: 2026-12-26
- Amends: ADR-0066 (programs people approve)

## Context

An automation that fails, or says too much, was changed by hand in its form, or by starting a conversation and explaining which
automation it is, what it does and what went wrong. The assistant could create an automation and write a new version of a program, but
not read why one had failed, nor change anything else in it.

Each new version of a program then asked for an approval, with only yes or no, where the other actions of the assistant can be allowed
for longer (ADR-0117).

## Decision

- **A button on each automation**, in the list, on its page, beside a run that failed and in the inbox of its messages. It opens a
  window with what is asked most often (repair, shorter messages, less often, better) and a field for one's own words. Beside a run
  that failed, one click starts the request.
- **The conversation knows its automation.** `POST /automations/{id}/ask` starts a request in a conversation of its own, whose
  `automation_id` stays for what follows there. The assistant is told the id and has the tools at hand. The name, the settings and the runs
  are not in its instructions: it reads them with a tool, as data, since what a run answered or printed may come from a website
  (ADR-0039).
- **It is an ordinary request**, on the main screen, with its steps, its questions and its approvals. An answer inside the window would
  have needed all of them a second time.
- **Two tools**: `read_automation` (settings, program, last runs with their errors and answers) and `change_automation` (name, goal,
  request, texts, time, pause). A program is still changed by a version that the person approves on screen.
- **Each change shows what it was and what it becomes**, with the next runs when the time changes. A change that is not possible is said to
  the assistant before anybody is asked; so is an automation that is not complete, which used to be refused after the person had said yes.
- **The next versions may run without asking.** The arrow of Approve has "Always, for this automation". A new version then runs by itself
  when its test has passed and it goes no further than the version that runs: no other site, no more wakes, the same request to the
  assistant when it wakes, no other or larger permission. Any other one waits for the person, and says why. Only the person says so, from the
  app or the terminal, and takes it back on the page of the automation; the journal marks what ran without them.
- **The test of such a version is not asked about either**, even once the request has read what the last runs found (ADR-0039): it reaches
  nothing that the next run would not. Asking there would have been one question for each version, which is what the person gave up.
- **No automation changes another**: a run started by one cannot call these tools to write.

## Consequences

- One request to the model for each click, in the person's budget. Without a model, the buttons are off and say why.
- The conversation keeps no reference to the automation in the database: once it is deleted, the conversation is one like any other.
- `change_automation` does not change what starts an automation, only when: another event is another automation.

- Under "Always", the code itself is no longer read by anybody before it runs. What it can reach and do stays what the person approved, and
  it still runs in the sandbox; a program that gives a wrong answer is the risk that is taken.

## Considered

- **Filling the message field**, for the person to send: they would still have to say what went wrong, and the assistant to find which
  automation it is by its name.
- **Always, whatever the version asks**: a page that the assistant read could then widen what a program reaches (ADR-0009).
- **Approving when the version is written**, before its test: a program that does not even start would replace one that works.
- **Changing at once what is small**, such as the time: the person would learn of it afterwards. One click to approve is little.

The two tools were first written for ADR-0194, which adds what Bragnan proposes by itself.
