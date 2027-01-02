# ADR-0306: A connected home on a page

Status: Accepted · Date: 2027-01-02 · Completes [ADR-0260](0260-pages-people-arrange.md), [ADR-0270](0270-pages-shown-to-others.md), [ADR-0289](0289-data-of-pages-read-in-an-api.md)

## Context
People who have connected lights, shutters or a heating look at them and press them many times a day, which is what a page is for. Most of these devices, whatever their brand, are brought together by Home Assistant, which a person can already connect among their APIs, so that the
assistant reads it and, when the person lets it, changes it after asking. On a page, a light that asks for an approval would be useless, and a door that opens by mistake would be serious.

## Decision
- **One widget, `devices`, through the connection that exists.** It holds which connection and which devices, nothing else. No other key, no other address to configure, no part that runs by itself on the server.
- **The home belongs to who connected it.** Whoever else sees a shared page reads one sentence. The server decides it, by the owner of the connection, for reading and for commanding.
- **Commanded by a press, and by nothing else.** The route that commands is called by the screens, for the person who is signed in. The assistant has no tool that leads there: what it does in a home goes on through its API tools, which ask. It can put the widget on a page.
- **Only if the connection may change things.** The choice the person made for this API holds here: one that only reads shows the devices without their buttons, and says where to change that. A rule of the instance or of the person that forbids calling APIs holds too.
- **A short list of actions, for known kinds of devices** (on, off, a level, open, close, stop, lock, unlock, a temperature, run, play, pause), each translated by the server into one service of Home Assistant, for a device that it knows. Never the name of a service given by the screen.
- **What lets somebody in is asked first**: unlocking, and opening a garage, a door or a gate. A lock that wants a code is not commanded: Bragnan would have to keep the code.
- **Home Assistant tells nothing by itself here**: it is asked while a page that shows it is open, every quarter of a minute, sooner while a shutter moves, much later when it does not answer. What was pressed is shown at once, then read again.
- **Each command is in the audit log**, with the device and the action.

## Considered
- **The stream of events of Home Assistant** (its WebSocket): a connection kept open for each person, to spare one light request a few times a minute while somebody looks. It can replace the reading later without changing the widget.
- **Talking to each brand**: dozens of protocols and accounts, which Home Assistant does already.
- **A switch of its own for administrators**: the widget does nothing that the connection does not allow, and APIs have their switch.
