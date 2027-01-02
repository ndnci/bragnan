# ADR-0309: Homes, their systems and who opens them

Status: Accepted · Date: 2027-01-02 · Amends [ADR-0306](0306-a-connected-home-on-a-page.md)

## Context
A connected home was a widget over one person's connection to Home Assistant. Whoever lives there too could not use it, somebody with two homes had two unnamed lists of devices, and nothing in Bragnan was the home itself: its rooms, its people. Other systems than Home Assistant exist, and a home
often has more than one.

## Decision
- **A home is a thing of its own** (`homes`): a name, the systems it gathers, how its devices are arranged, and who opens it. A person makes as many as they want. It has a screen, `/home`, on the web and in the phone app, and `bragnan home` in the terminal.
- **A system is a connection that exists already**, among the APIs of whoever adds it (`home_hubs`). No second place for keys, addresses or rules: turning the connection off, or forbidding it to change things, holds in the home. Another kind of system is another ready-made API and its translation into the same devices and actions.
- **Each system is asked with the key of who connected it**, by the server, once the database has said what the caller may do in this home (`app_home_access`). The others learn its name and who connected it, never its address nor its key.
- **Three roles are given: see, command, manage**; to a person or to a whole shared space, among those one shares a space with. Only the owner deletes the home or makes somebody manage it. Whoever is let in is told once.
- **Somebody who stops managing a home takes their systems with them**, by a trigger: their key never serves people whom they can no longer see. Leaving the space that opened the home does the same.
- **A device is named by the number of its system in the home and its own id** (`1/light.kitchen`). The number of a system that was taken off is never given again, so a widget cannot point to another device by accident.
- **Devices are found, never declared.** Names and rooms come from the system; the home keeps only what somebody changed, for everyone who opens it. Typing a device by hand would describe something that Bragnan cannot reach.
- **Each system is waited for on its own**, for a limited time. One that does not answer is said, and the others are shown.
- **The feature is on, and hidden from the menus until each person shows it** (`hidden` in `contracts/features.json`): most people have no connected home. What a person chose is kept as their choice, in both directions.
- **What ADR-0306 decided holds**: a short list of actions, by a press, what lets somebody in asked first, each command in the audit log. Its widget now names a home; those made before go on with their connection.

## Considered
- **Sharing the connection to the API itself**: it would give the whole API of Home Assistant, administration included, to whoever is let in, and to their assistant.
- **A home per shared space**: simpler to share, but a home is often opened to two people of a space, or to a guest who only sees.
- **Keeping a copy of the devices in the database**: a state that is a minute old is wrong, and a list of what is in somebody's home is better not kept.
- **Connecting Apple Home and Google Home directly**: Apple opens HomeKit to apps on its own devices only, and Google's interfaces are for approved companies. Home Assistant reaches what they command.
