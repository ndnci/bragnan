# ADR-0168: Bragnan reads when a model ends

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0086 (which model creates what), ADR-0076 (choosing a model)

## Context

Services stop their models. In December 2026 Bragnan's own defaults for the voice were about to stop, and only a person who
read the site of the service could know. The lists of models were already read from each service, but the day a model ends,
which several of them write there, was thrown away, and a list was only read again when somebody pressed a button.

## Decision

- **The end is read where the service writes it**: `shutdown_date` (OpenAI), `expiration_date` (OpenRouter), `deprecation`
  and `deprecation_replacement_model` (Mistral), `retires_at` (Anthropic). `ModelInfo` keeps the day (`ends`) and what the
  service recommends (`instead`). A service that says nothing simply takes the model out of its list, and that is seen too.
- **The lists are read again once a day** (`models.refresh`): one light request for each service, not repeated when it fails,
  and left out on a server that suffers. A service that does not answer, or gives an empty list, keeps the list it had.
- **A model that ends within 60 days is not picked by itself**: not as a suggestion, not for the voice, not for what is
  created. It stays in the lists, after the others, with its day, since a person may still want it until then.
- **Whoever chose it is told**, at the first reading that finds it within 45 days, then within a week, and when it is gone
  from the list: the person for their own choices, those who look after a space for its choices, those who look after the
  models for what is for everyone. The notification opens the screen where it is changed.
- **A choice is never changed for somebody**: models differ in price and in what they do. The one exception stays the list in
  `retired.rs`, for models of OpenAI whose replacement does the same thing through another call.

## Consequences

- The names of models left in the code are only preferences among what the service lists. When one of them ends, the next
  one takes its place without a new version of Bragnan.
- A model that nobody chose ends without a word.
- A list that somebody reads again by hand on the day a model leaves it hides that departure from the daily reading. The
  screen where they did it no longer offers the model.
