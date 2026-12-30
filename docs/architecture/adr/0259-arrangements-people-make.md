# ADR-0259: Arrangements of the home screen that people make

- Status: accepted
- Date: 2026-12-30
- Completes: ADR-0156 (arrangements of the home screen)
- Uses: ADR-0092 (preferences of a person), ADR-0111 (everything everywhere), ADR-0258 (the colour of the interface)

## Context

Six arrangements suit most people, and none suits everyone: one wants the list on the right, another long answers that show whole, a
third no sphere and larger words. A seventh and an eighth arrangement would make the choice harder for all.

## Decision

- **An arrangement somebody makes is a short list of settings** (`made` of `contracts/layouts.json`): where the list, the sphere, the
  answer and the message box go, one answer or the whole topic, whether a long answer shows whole, the steps, the greeting, the width,
  the size of the text, the spacing, the sky, a swipe on a phone, a colour. Each has a few values, and the first one is the usual one.
- **Planned places, not a free grid.** The parts of the home screen need one another: the box is under the conversation, the steps go
  with the answer. Every combination works on every width, and a later version may change a part without breaking what people made.
- **Always written the same way** (`flow=thread,list=left,…`, every setting in the order of the contract). Two that look the same are the
  same text, which is enough to refuse a duplicate and to name the one that exists. What would change nothing has its usual value: a
  thread always shows whole answers, an answer beside is always beside a thread.
- **They are the person's** (`home_layouts`, row-level security), twenty at most, each with a name. The choice is `own:<id>` in the same
  preferences as before; once deleted, the arrangement of the instance is back.
- **The drawing comes from the settings** (`zonesOf` in `packages/client/src/layouts.ts`): the example beside the choices, the cards and
  the phone show the same thing. The example is made of a conversation written for it, not of the person's own.
- **Dragging is one more way**: the list, the sphere, the answer and the box are dragged to their places on the example. Each choice is also
  a button beside it, for the keyboard, a screen reader and a finger.
- **On a phone, what means something there is kept**: nothing is side by side. The phone app makes them too, with lists.
- **Administrators make the one of the instance** with the same screen. It is kept in the setting itself (`made:…`), not in anybody's list.
- **The sphere and the steps are said by the arrangement**: the switches that add them to those of the list are not shown for one that
  somebody made, so that two places never disagree.
- In a terminal: `bragnan settings layouts --keep "Evening" --with list=left --with text=large`, `--made` for what there is, `--delete`.
  The assistant gives the link to the screen.

## Consequences

- A new setting has its line in the contract, its values in `crates/core/src/layouts.rs`, its texts, its icon, its rule in `home.css` and
  its part of `zonesOf`. What was kept before has its usual value: `made` reads it again and writes it whole.
- The arrangements of the list can be written as settings (`settingsOf`): making one starts from what is on screen.

## Considered

- **A free grid of tiles**: it suits pages of information, which have their own feature, not a conversation.
- **Styles written by people**: they would break at the next version, and could show something that is not there.
