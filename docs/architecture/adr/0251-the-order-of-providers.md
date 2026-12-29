# ADR-0251: The order of the providers

- Status: Accepted (2026-12-29)
- Amends: ADR-0085 (another provider takes over)

## Context

When a provider fails or has no credit left, the request goes on with the other providers the person can use (ADR-0085). Which one came after which was decided by the day
they were added, and nothing on screen said so. Somebody with a cheap provider and an expensive one could not choose who takes over from whom, and had to know that
"Use by default" was the only choice.

## Decision

**The list on the screen is the order.** One's own providers have theirs, in My Bragnan, Models; those lent to everyone have another, that administrators choose in
Administration. Two buttons on each card move it up or down. One's own always come before those that are lent.

**The first that is on and answers messages is the default.** There are not two things to set. "Use by default" stays, for who wants only that. A provider that is off, or
that only makes pictures or sounds, keeps its place in the list and is never the default.

**The others take over in this order**, with the same limits as before: four at most, only local ones for the local and private profile, and never when an administrator
turned the relay off. The models chosen in "Models for…" still come first.

What makes pictures, videos and sounds without a list of its own reads the same order.

A new provider comes last. One that starts or stops being shared comes last in its new list.

## Rejected

- *Dragging the cards.* They are tall, and a finger scrolls the page with the same gesture. Two buttons work with a mouse, a finger and a keyboard.
- *One order for one's own and the lent ones together.* What is lent is billed to somebody else: it would take the place of one's own without a word.
