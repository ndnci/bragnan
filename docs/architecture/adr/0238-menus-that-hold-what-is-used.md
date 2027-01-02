# ADR-0238: Menus that hold what is used

- Status: accepted
- Date: 2026-12-29

## Context

My Bragnan had 31 entries and Administration 27. Every feature had added its own, whether it was on or not: somebody who has
neither a robot to train nor a company directory read about both. Two entries were often one subject (storage, and online drives).
Only an administrator could see what the instance can do; somebody whose feature was off found a screen that could not be used, or no
trace of it. And the search finds words: it does not help who does not know what a thing is called.

## Decision

- **An entry of a menu may have pages.** `apps/web/src/lib/menuPages.ts` puts the sections that go together under one entry: 18
  entries in My Bragnan and 12 in Administration. Inside one, the menu is its pages, with a way back above them, and the page says where
  it is. On a phone the entry unfolds in the list. Keyboard: the arrows go along the entries, Enter goes into one.
- **A section keeps its address**, whatever the entry it is in. Moving one is a line of that file and breaks no link. What was in
  Profile about the home screen has a page of its own (`/account/home`), and the old addresses of the arrangements lead to it.
- **A feature that is off is in no menu.** Its address says that it is off, with the way to turn it on or to ask for it. Eleven more
  features have a switch (`contracts/features.json`): chats, drives and paired computers are on; ways out, local models, science kits, training,
  GitHub, virtual cards, single sign-on and roles of one's own are off on a new instance. **On an instance that already uses one, the
  migration leaves it on.**
- **Off means off on the server too.** A feature lists the addresses of the API that are its own (`paths`): while it is off, adding and
  changing are refused, reading and deleting still work, so nobody is kept from their own data.
- **What is in use is not turned off by one click** when it would lock people out (single sign-on that is set up) or send traffic from the
  server's own address without a word (ways out that exist). The switch says what to remove first.
- **Everybody has the list**: My Bragnan → Features, `GET /api/v1/features`. What somebody does not use, they hide: its screens leave their own menus,
  it goes on working, and nobody else sees a change (`preferences.hidden_features`). What is off they ask for, and what is on they can ask to be
  turned off, with a reason. The request is a proposal like those of the assistant (ADR-0140), so the administrators have one list to
  answer, on top of their switches.
- **The assistant knows what somebody hid**, and only that it is hidden. When they look for it, it shows a card (ADR-0140, kind `show`) whose button puts the screens back in
  their menus. It is theirs alone: no role is needed and no administrator is asked. What is off already has its card, which an administrator accepts and the others send.
  The assistant shows nothing again by itself.
- **Search with Bragnan**: the last line of the search hands what was typed to the assistant, as when it looks for a past request
  (ADR-0119): a private request, with tools that only read what the server holds. It answers with addresses, and only those that the app has
  are shown.

## Consequences

- A test refuses a section that is in no entry, or in two, and an entry without a name.
- Hiding is not a permission: the address of what is hidden still opens. Permissions are roles.
- `bragnan features` in a terminal gives the list to anybody, with `ask`, `hide` and `show`; `bragnan requests find --everywhere` is the search.
- The search with Bragnan costs what a request costs, and is only started by a press.

## Not chosen

- **Tabs at the top of a page** for what goes together: on a narrow window they are a second menu that scrolls sideways.
- **Hiding by itself what was not used for a while**: a menu that changes alone is a menu one has to learn again.
- **The assistant's search at every key**: it would cost money while somebody types.
