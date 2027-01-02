# ADR-0310: The assistant reads and commands the home, and never opens a way in alone

Status: Accepted · Date: 2027-01-02 · Completes [ADR-0309](0309-homes.md), [ADR-0097](0097-modes.md) and [ADR-0039](0039-outside-content-raises-the-bar.md)

## Context
“Is the garage closed?” and “turn off the living room” are what people ask of an assistant first. Until now it could only call the API of Home Assistant, and only for whoever had connected it: it read every entity of the house, wrote its calls by hand, and knew neither the rooms nor the names given in Bragnan. Somebody who was let into a home could ask nothing at all.

## Decision
- **Two tools, `home_devices` and `home_command`**, over the same code as the screen: the homes that are open to the person, with what they may do there, and never a device that is hidden. One reads and the other changes, so each has its own rule in Permissions.
- **One call, one action, several devices**: “turn off the living room” is one question to the person, which names every device in their language. What cannot be done is refused before anybody is asked.
- **What lets somebody in is an action of its own.** `unlock` and `open_entrance` (a garage, a door, a gate, and what opens without saying what it is) ask the person every time: no permission kept for later, no mode of the instance and no conversation where everything is accepted answers for them. `open` refuses such a device and names the other action, so the rule holds on the call alone, whatever the state of the house.
- **The same through another door.** A call to the API itself (`api_write`, `call_api`) that reaches the locks, the covers, the alarm, or what can make a house do anything (`homeassistant`, a scene made in the call, a new automation) asks every time as well. Its address is compared once decoded.
- **Having read the home is no reason to ask.** An outgoing action asks once a request has read outside content. What a house says is outside content, and it is also what a command acts on: a person who allowed commands would be asked each time. So what these two tools brought does not count for `home_command`; a web page, an email or a file still does.
- **The audit log says who commanded**: the person, or the assistant with the request.
- **Connecting a system, arranging a home and letting people in stay with the person**, on the screen.

## Considered
- **Asking only for devices that the model calls dangerous**: what a model says never changes what it may do.
- **Reading the device when the rule is applied**: the rule would depend on a system that may not answer, and on what it says at that moment.
- **Asking before every scene, script and button**: what they do is known only in the house, and a scene that dims the lights would ask as a door does. They ask like any other command, and the text of the tool in Permissions says what to mind.
