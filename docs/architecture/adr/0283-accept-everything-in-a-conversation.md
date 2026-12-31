# ADR-0283: Accept everything in a conversation

- Status: Accepted (2026-12-31)
- Amends: ADR-0097 (modes), ADR-0117 (approvals in one go)
- Uses: ADR-0039 (outside content), ADR-0195 (second look), ADR-0196 (traps and secrets), ADR-0269 (usual options)

## Context

An answer can already count for longer: this tool, this service, or everything for this request or an hour. That "everything" leaves out what asks every
time and what is on the list of ADR-0097, comes only on a card, and ends with the request. A person who works on something for an hour still answers one
card after the other. The other way out, the free mode, is the administrator's, and is for every request of everybody.

## Decision

### The person accepts beforehand, for one conversation

A switch in the message box, **Accept everything**, is kept on the conversation. It can be turned on before the first message, between two, or while a
request waits: what waits is then looked at again and goes on. It stays until the person takes it away. New conversations start without it, unless the
person chose it for all of them.

### It answers, it does not change the rules

The rules decide as before. Where a call would wait for the person, the executor writes the approval as accepted (`remember` = `conversation`) and goes on. So:

- what was done without asking leaves the same trace as an answer;
- a computer of the person, which wants to know that they approved, is told so, and what it refuses stays refused;
- what the person blocked, what their role does not allow and the kill switches are not touched.

No notification leaves and no card is shown. The second look (ADR-0195) is not made: its question would be answered yes.

### What still waits

- Paying, unless the instance took it off the list of ADR-0097.
- Turning on a feature and changing a setting of the instance: the assistant would widen its own powers.
- Deleting an entry of the vault: it may be the only way into an account.
- Taking the browser over: only the person can.
- A secret on its way out and a request that met a trap (ADR-0196): somebody else may be speaking.
- The tools the person set to ask, and the checks that people wrote.

Programs of automations wait on their own screen, as in the free mode: they run later, without the person.

### Only the person turns it on

No tool does, and the assistant is told so. The setting that has it in every new conversation is a screen for the assistant, not something it changes. The API
takes it from whoever may answer an approval for the person. Each change is written in the audit log.

### Not everywhere

A group tied to a shared space is left out: others write in it. Automations are left out as well: they have answers of their own (ADR-0268). In the chat
apps there is no command for it: one word alone is a command there, and somebody who answers "accept" to a card would accept everything.

### On by default, off in one place

`feature_accept_all` is on: nothing changes for anybody before they turn it on for a conversation. Turned off, it stops at the next action of every request.

## Consequences

- A page that misleads the assistant without looking like a trap can have it send or delete something. The switch says it before, the label stays on screen, and
  the steps and Activity show what was done.
- A member can be freer in a conversation than the administrator's careful mode. An administrator who does not want that turns the feature off.

## Rejected

- **No exception at all.** The few that stay are rare in ordinary work, and are those where one mistake is not taken back or where somebody else may be speaking.
- **One switch for everything, for good.** It would be forgotten. The preference for new conversations exists, and shows its label each time.
- **Longer grants** (ADR-0117) for each kind of thing: the person would still meet the first card of each.
- **A model that decides what to let through.** It costs a call for each action, and can be misled by the same page.
