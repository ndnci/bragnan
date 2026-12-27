# ADR-0173: The requests of a person see each other, tell each other what they found, wait for one another and hand work over

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0039 (what counts as outside content), ADR-0172 (what makes a request go on by itself)

## Context

A person's requests work side by side and know nothing of each other. One finds the dates that another one needs, and the person has to
carry them over. A long piece of work asked in passing holds the answer to the rest, since the helpers of a request (`delegate`)
end with it.

## Decision

- **Four tools**, for the requests of one person: `other_requests` (which ones there are, and where they are), `tell_request` (a message,
  read before the next step), `wait_for_request` (the result of another one, once it ends) and `hand_over` (a new request, with its own
  card, for work that stands by itself).
- **What comes from another request is information.** It has not the authority of the person: it orders nothing and allows nothing. A
  request that was handed over has the origin `request`: its words are never taken for the person's, by memory, by what
  counts as given by the person, or by what learns from requests.
- **Outside content is contagious.** When the author of a message, of a piece of work or of a result had read outside content, so has
  the one that reads it (`run_words.outside`): the same questions are asked. Going through another request washes nothing.
- **Never from one person to another**, and never with a private request, which neither sees the others nor is seen.
- **A wait holds nothing.** The request is paused and keeps no place. It goes on when the other one ends, however it ends, when
  it is written to, when the person says "Go on now", or when its time is over: one hour at first, one day at most. The sweep that looks for
  lost requests finds the waits that nothing ended. Its step stays open: the same call, made again, reads the result.
- **No circle.** A request cannot wait for one that waits for it, whatever the number of requests in between.
- **It comes to an end.** A request sends 10 messages and hands 5 pieces of work over at most, and one that was handed over hands
  nothing over. A new request counts in those the person may have in progress.
- **What the person chose follows the work**: the model, how much it thinks, its urgency, its time. A request with a budget of
  its own hands nothing over, since the work would not count in it.
- **All of it is seen.** A message is a step in both requests, with a link from one to the other. A request handed over says by which one, and
  one that waits says for which one.
- **It has the tools when another one is there.** A request is given few tools, chosen by what it is about, which says nothing of the
  others. As soon as another request of the person is under way, it has these four.
- **Two switches.** Each person has one (My Bragnan, Assistant), on at first. The instance has one
  (Administration, Features, `requests_together`), which takes the tools away for everyone.

## Consequences

- An urgent request (ADR-0172) comes first: one whose wait ends meanwhile lets it go first, then goes on.
- The words told to a request stay in it when the request that said them is deleted, as any other step.
- Helpers never have these tools: they work for one request, and it speaks for them.

## Considered

- **One shared conversation for all requests**: each would pay for the words of the others at every step, and what one read on the web
  would reach all of them.
- **Letting a request give orders to another one, or pause it**: a web page read by the first would then command the second.
- **Waiting inside the worker**: a place held for an hour, and four waits stop the requests of a person.
