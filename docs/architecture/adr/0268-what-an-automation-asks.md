# ADR-0268: What an automation asks says so, is allowed for its runs, and is said again once

Status: Accepted · Date: 2026-12-30 · Amends [ADR-0117](0117-approvals-in-one-go.md), [ADR-0224](0224-reminders-of-what-waits.md),
[ADR-0225](0225-longer-answers-for-connected-services.md)

## Context
A person had two automations, at seven and at eight every morning. Both search the web through a service they connected, and that call
asks for an approval. By noon they had received six messages that all said "Your approval is needed", with the name of a tool and a link to the home
page. They did not know that these were about automations, nor that the day before they had answered the very same questions:

- "Until this request ends" was their answer. Each run of an automation is another request, so it covered one morning.
- "Always" covered every call of that tool, in any conversation, some of which cost money. They did not want to give that much.
- Each question had its own reminders, an hour and four hours after it, so that two questions an hour apart never fell together.

## Decision
- **The message names the automation**, and what it stopped before: "“Mentions” waits for your approval". What the call would send is not
  in it, since it goes through chat apps and mail servers; it is on the card. The link opens the request, where the buttons are.
- **An answer can count for every run of the automation that asks, and for nothing else.** It is a grant like the others, about one
  automation in place of one request or of everything. The card says that the automation will ask again at each run, and has a button for
  that answer; it is also in the arrow of **Allow**, on the web, the phone and the terminal.
- **It can count for every automation**, those to come included, for people whose automations all use the same service. It is wider than one automation and
  narrower than "always", which holds in conversations too: there, Bragnan still asks. It takes the place of what was allowed in one of them.
- What can be allowed that way is what can be allowed for good (ADR-0117, ADR-0225): never a critical action of Bragnan's own, a secret that would
  leave, or a request that a page tried to steer. With everything of a service, it leaves out what the service says destroys something.
- Permissions lists it with the name of the automation, and takes it back. It goes with the automation, and with a rule set on the tool.
- **What waits is said again together.** A reminder takes with it what would be due before the following one could go. When something else that
  waits was told less than a first wait ago, the reminder goes with that one's: once at most, so that a flow of new questions never silences an
  old one.

## Alternatives considered
- **Making "until this request ends" cover the next runs.** Rejected: the same words would mean two things, and people who chose them for one
  morning would have opened every morning.
- **Allowing by itself what was allowed the day before.** Rejected: nobody would have said yes to it.
- **One message a day for everything that waits.** Rejected: an automation of the morning would wait for the evening. People can choose the daily digest
  for a subject.
- **Asking when the automation is made.** What it will call is not known then: the model chooses at each run. The first run asks, and one answer
  is enough.

## Consequences
- A person who allows an action in an automation is not asked about what that action is given there: a page the automation reads could shape it. The button
  says so, and the automation is the only place where it holds.
- Two questions an hour apart make four messages in the first five hours in place of six; an automation that is allowed makes none.
