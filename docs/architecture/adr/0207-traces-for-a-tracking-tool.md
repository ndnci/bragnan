# ADR-0207: Traces for a tracking tool

- Status: Accepted (2026-12-26)
- Uses: [ADR-0083](0083-settings-of-the-instance-in-the-app.md) (settings in the app), ADR-0127 (tries that end), ADR-0157 (the list of features), ADR-0118 (private conversations)

## Context

Whoever runs an instance for a team often follows their other assistants in a tool made for it: Langfuse, or any tool that reads OpenTelemetry. Statistics
says what Bragnan costs and Activity shows each request to its person, but neither puts Bragnan beside the rest, nor shows over weeks which tool or which model is slow.

## Decision

**What each request did goes to the tool an administrator names**, off until then. Langfuse, or anything that takes OpenTelemetry traces by HTTP, in JSON, with the names that
OpenTelemetry gives to the work of models (`gen_ai.*`).

**Never a word of anyone.** Durations, kinds of steps, names of tools and models, tokens, costs, how it ended with its code, and numbers for the person, the conversation and the request
that mean nothing outside of the instance. No message, no answer, no title, no summary, no address, no text of an error. There is no option to add them: a tool that several people read is not
where the conversations of others belong.

**Private conversations are left out altogether**, with the requests that helped them. Even their number would say something.

**Sent from what the database already holds, once a request ended.** The worker looks every fifteen seconds. A tool that is slow or away slows no request, nothing is added to
the path of a request, and a worker that restarts loses nothing. The price is that a request is not seen while it runs.

**From the moment it is turned on.** What was before is not sent, and turning it off forgets where it was. A request that ended more than a day ago is not sent either, so a tool that was away
for a week is not given a week at once.

**A tool that fails is asked nine times over about three days, then no more**; one that refuses the key or the message is not asked again. Health says so with the exact reason, and a change of the
settings starts again.

**The message is written by hand**, a hundred lines, rather than with the libraries of OpenTelemetry: those follow a program as it runs and keep in memory what they could not send, while everything
here is already in the database.

**The key goes to one address.** It is sealed like every secret, and asked again when the address changes. The address may be on the private network: an administrator typed it, after their
password.

## Not done

- The words of requests, even as a choice.
- Metrics and logs of the server: Health and the log of each service have them.
- Scores and comments made in the tool do not come back.

## Consequences

- A line of cost in dollars is under the name that tools add up; another currency is under a name of Bragnan, so that nobody adds euros to dollars.
- `runs` has an index on when a request ended.
