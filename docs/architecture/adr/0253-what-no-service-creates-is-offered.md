# ADR-0253: What no service creates is offered

- Status: Accepted (2026-12-29)
- Extends: ADR-0086 (creating images, videos and sounds), ADR-0091 (asking for a feature that is off), ADR-0140 (cards)

## Context

When a request needed an image, a video or a sound and no connected service creates it, the assistant said so and named a screen. Someone
who may not open that screen had to find an administrator by themselves, and nobody was told once a service was there.

What a connected service creates needs no offer: it is already used without being chosen (ADR-0086).

## Decision

**Images, videos, music, sound effects and speech are five more things that can be asked for**, like the browser or the web search. The tools
that create tell the model to ask instead of only saying that they cannot.

- **An administrator gets a card under the answer**, with the services that do it, read from what each provider creates and never from
  the model, and a button to the screen where one is added. Nothing is approved: a key is needed, and only a person types it.
- **Anyone else sends the request to those who manage the models**, after one approval, or adds a service of their own.
- **Adding a service answers everybody.** The card of who added it is closed, with its button to go on. When it is shared, whoever asked is
  told. A service one keeps for oneself answers nobody else, and nothing crosses to another organization.

## Rejected

- *Proposing the cheapest service.* Bragnan does not know their prices (they are entered, never invented): a wrong number would decide for people.
- *Three-dimensional objects.* Bragnan draws 3D scenes in its answers with any model that writes text, and no connected service creates others today: a card
  would lead nowhere.
