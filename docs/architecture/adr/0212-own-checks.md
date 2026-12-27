# ADR-0212: Checks people write themselves

- Status: Accepted (2026-12-26)
- Uses: [ADR-0046](0046-javascript-apps.md) (the JavaScript runtime of apps), [ADR-0157](0157-what-is-on-or-off.md) (what is on or off)
- Completes: ADR-0009 (policy of tools), ADR-0097 (how free the assistant is), [ADR-0195](0195-second-opinion.md) (a second opinion)

## Context

The rules decide by action: allow, ask, never. They cannot say "emails only to our addresses", "nothing leaves at night", "this word stays here", or
"hide card numbers in what you read". Each of these is one line for whoever knows a little programming, and there would be no end to a screen that
offered them all.

## Decision

**A check is a short JavaScript program with a function `before`, `after`, or both.** `before(action)` gives back `ask(why)`, `refuse(why)` or nothing.
`after(action, result)` gives back another text in place of the result, or nothing. It looks at the actions that were chosen, or at all of them.

**It only ever tightens.** The rules come first. What they refuse is not shown to a check, what they ask is still asked, and nothing that a check gives
back means "allow". A refusal wins over a question; those of the instance run before those of the person. A check that asks is asked about alone: no
answer is good for the next action, and the reason on the card is the name of the check with its words.

**One that does not work does not let go on.** Too long, too much memory, a mistake, an answer that is none of the three: before an action, the person
decides; after it, the result is kept back, and the assistant is told not to do the action again. The check says so on its card.

**It reaches nothing.** It runs in the WebAssembly runtime of apps, with no permission: no network, no file, no storage, no key, 32 MB and two seconds.
The runtime forgets it after each run, so that nothing passes from one action, or one person, to the next.

**Whose they are.** Each person writes theirs in **My Bragnan → Permissions**; they run in their requests only, and nobody else sees them. Those who set
the instance up write those of everyone in **Administration → Instance**. People see the name of these and what they look at, not their program. When
one fails in somebody's request, its author learns that it failed and never the words of the error, which could hold what was asked.

**The assistant cannot touch them.** It knows what they are and writes a program when asked, in the conversation. The person pastes it, tries it and
saves it. No tool adds, changes or removes one, and the registry refuses a tool with such a name.

**Off by default**: they are for people who write programs, and a wrong one stops useful actions.

## Where they run

Around every call of the assistant, in a request, an automation or a helper, and around what another program does through the MCP server of Bragnan, where a check that
asks refuses, since nobody can answer there. A helper cannot ask either: the action goes back to the main agent.

Not around what the person does by hand on a screen, a button of an app included, nor around the internal tools of the assistant (its plan, its search
for a tool). `after` sees the text given to the model, not files nor pictures.

## Rejected

- **A program on the server, or an address that is called**: it would need a shell or a way out, and an answer that never comes would stop everything.
- **Letting a check allow**: one mistake in it would open what the person had closed.
- **A list of conditions to fill in**: the ready checks cover the common ones, and a program covers the others.
