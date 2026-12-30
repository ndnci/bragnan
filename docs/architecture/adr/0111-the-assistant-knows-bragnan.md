# ADR-0111: The assistant knows Bragnan, and everything is everywhere

Status: Accepted, amended on 2026-12-28 (a search that misses proves nothing) and 2026-12-30 (its address) · Date: 2026-12-22

Amends ADR-0040 (settings from the chat) and ADR-0091 (what can be asked for).

## Context
The assistant knew its tools, the person's settings and the places of the app. It did not know what
Bragnan offers beyond them: that a web search service could be set up, that kits exist, that a calendar
could be connected. It then answered that it could not, or invented a menu. It could name a screen but
not link to it. The settings of the instance could only be changed in Administration, and only the
features of the code sandbox could be asked for from a conversation.

Behind this is a rule that nothing stated: what can be done in one place should be possible in the
others, and the assistant should know it.

## Decision

### Everything everywhere
What can be changed in the app can be changed in the terminal, and the other way round, and the assistant
knows that it exists, where it is, and can change it or open the way to it. `AGENTS.md` asks this of
every new screen and setting, and tests compare the lists: a menu, a section or a setting the assistant
does not know about fails them.

### A list of what Bragnan does
`about_bragnan` answers from one table (`crates/agent/src/about.rs`): each feature, what it is for, the
address of its screen, and where it stands **for this person now**: ready, off, not set up, nothing
connected yet, or not allowed by their role. The state is read when it is asked, never written in the
instructions, where it would grow with every feature and age. The tool is always offered: a request in a
language other than English shares no word with its description, and would not find it.

### Links to the app in an answer
`[Files](/files)` opens the screen in the app. A link is one only when its address is in the table of
addresses (ADR-0081); anything else that starts with `/` stays text. A chat app, which is not on the
instance's site, receives the whole address. Opening an address changes nothing by itself, so a page that
would have such a link written gains nothing.

### Where it is (added 2026-12-30)
Somebody who was registering an app at another service was told to give the address of the project's site as the one to come back to: the
assistant only knew the paths of its screens. The instructions of every request now give the public address of the instance, and where a
sign-in comes back. It is the main domain (ADR-0075), so a change of domain changes it at once.

### Settings of the instance from the chat
`find_settings` also lists the settings of the instance that the person's role covers.
`change_instance_setting` changes those that their screen changes without a password, a secret or a
check with another service: sizes, durations, limits of requests, what happens when a model fails, learning.
- It is asked **every time**, in every mode: only the person answers (`Stake::Person`). The request
  shows the setting, its value now and the new one, in their language.
- The same function as the screen checks and saves it, the database refuses anyone whose role does not cover it,
  and it is in the audit log.
- For the others the assistant gives the link. A key never goes through a conversation, and a setting
  that asks for the password on its screen (what may be reached or trusted, who may sign in) keeps doing so.

### Asking for more than the sandbox
`request_feature` also takes a web search service, the voice service, a chat app and a science kit. Nobody's
approval sets those up: an administrator is given the link to the screen, anyone else sends the
administrators a request, which says what it is for. Search and voice are answered by themselves once they
work; for a chat app or a kit, the administrator says that it is there.

### A search that misses proves nothing (2026-12-28)
A site refused the address of a server, and the assistant told its person that no setting gives another one. The setting was there
(ADR-0137). Its search compared words, so that "IP address" or "blocked" missed it, and the answer of the tool said: "Bragnan has no such
setting, say so". Hence:
- What is looked up is described with the words of the problem, not only with those of the feature. A table of what people meet and of the
  setting that solves it is a test (`a_problem_finds_the_setting_that_solves_it`): a miss that somebody reports is a line in it.
- Where the instance has an embedder, the three closest by their meaning are added to those that share a word.
- Each answer also gives the names of all the others. It tells the model to search once more, then to say that it **found** none, never that
  there is none.
- When a page answers an ordinary refusal, the assistant is told that ways out exist, for the case where the page says that it blocks the
  address. Nothing is tried by itself: ADR-0137 stands.

## Alternatives considered
- **The list in the instructions.** Paid for at every request, and never exactly right for the person.
- **The documentation as a source for the assistant.** It describes Bragnan in general, not this instance,
  and what this person may do. It remains linked from the screens.
- **Changing any setting after an approval.** An approval is a click in a conversation that may have
  read a hostile page. The password on the screen is there for these settings.

## Consequences
- A new feature adds a line to the table, a new section or setting is found by the tests.
- One more tool is always offered; the number offered at once grows by one.
