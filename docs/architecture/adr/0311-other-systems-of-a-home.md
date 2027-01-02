# ADR-0311 — openHAB, Jeedom, Homey and Hubitat beside Home Assistant

- Status: accepted
- Date: 2027-01-02
- Completes [ADR-0306](0306-a-connected-home-on-a-page.md), [ADR-0309](0309-homes.md) and
  [ADR-0310](0310-the-assistant-commands-the-home.md)

## Context

A home gathers one or several systems (ADR-0309), and only Home Assistant could be one of them. Four others have an API on the
network of the house, with a key that its owner makes: openHAB, Jeedom, Homey Pro and Hubitat Elevation. They differ in everything:
how a key is sent, what a device is, what 0 and 100 mean, how an order is given, and how a refusal is said.

## Decision

- **One kind of device for all.** Each system is read with a few requests that change nothing (`crates/agent/src/home/`), and what
  it answers is made into the same devices as those of Home Assistant. Pages, rooms, people, the phone app, the terminal and the
  assistant's two tools know nothing of the system behind.
- **A device comes with its orders.** What can be asked of it is the list of requests that its system said it takes, kept ten
  minutes. A press sends one of them; no address ever comes from who presses, nor from the assistant.
- **The call alone does not say what it opens.** Turning on a lamp and opening a lock are the same address in these systems, with
  another number. So the assistant commands them by the devices of the home only (`home_command`): its general tool that writes to
  an API (`api_write`) refuses these four, and so do the buttons of an answer. An order sent to one of them through a connection
  made by hand is known by its address and refused the same way; with a whole address (`call_api`), it asks every time. Home
  Assistant says `lock` in the address, and keeps its rule.
- **What is not sure is shown, and not commanded**: a switch that is on a door, a gate or a lock in openHAB, where ON may lock or
  unlock; a relay that the owner of a Homey says is a garage; a Jeedom garage with a single button for both ways.
- **A GET may change something.** The Maker API of Hubitat opens a lock with a GET. A ready-made API can list the only GETs that
  read (`read_gets`); every other one counts as a change, for the assistant, for live views and for pages.
- **One address for everything.** Jeedom wants its key in the JSON body (`Auth::Body`), and the method in the body says whether a
  call reads (`read_posts` takes `/jeeApi.php#cmd::all`). This way of sending a key belongs to ready-made APIs: it is not
  offered for an API described by hand. An error that comes with HTTP 200 is an error.

## Consequences

- Homey needs a Homey Pro of 2023 or later: the other ones give no key. Hubitat shows the devices that its owner chose in Maker API.
- openHAB and Jeedom were tried for real, in containers with devices made up for it; Homey and Hubitat were written from their
  documentation, without a hub.
- Scenes come from openHAB and Homey. The scenarios of Jeedom, the flows of Homey and the rules of openHAB wait for the
  automations.
- Rooms and scenes are read again every ten minutes; what a device is at, each time it is shown.
