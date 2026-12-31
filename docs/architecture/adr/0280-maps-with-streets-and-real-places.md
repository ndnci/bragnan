# ADR-0280: A map has streets once they are asked for, and its places are real

Status: Accepted · Date: 2026-12-31 · Amends [ADR-0093](0093-views-of-an-answer.md) · Follows [ADR-0099](0099-research-tools.md), [ADR-0157](0157-what-is-on-or-off.md) and [ADR-0180](0180-players-of-other-sites.md)

## Context
`view:map` was a drawing of the world: fine for countries, useless for the restaurants of a district or a walk between three museums. And nothing
gave the assistant the position of a place: a model writes one from memory, wrong by a street or by a town, and a map makes it look certain.

The free services of OpenStreetMap were read one by one (their own pages, 2026-12-30 and 31). OpenFreeMap serves streets to any site and app, without a key,
a cookie or a limit, and forbids automated collection. Photon accepts "very occasional searches". Nominatim discourages searches from apps and counts all the copies of one
together; Overpass is for the community of OpenStreetMap; the public route services are for demonstrations.

## Decision
- **Places are looked for, never remembered.** The tool `find_places` asks Photon for an address, a name, or a kind of place around another. The server
  asks, so that the service sees neither the person nor their device: a question a second and 500 a day for the whole instance, each answer kept a day. An
  administrator may give the address of their own Photon, which has no limit. The help of `view:map` says where positions come from.
- **The drawing stays, and the streets come after a press.** The device keeps that choice, and one press takes it back. What OpenFreeMap learns is said beside the
  button: the address of the connection and the area shown. The browser asks it directly: relaying its tiles would be the automated collection that it forbids.
- **A page of its own draws the streets** (`packages/maps`, MapLibre, BSD): the web app shows it in a frame, the phone app in a web view, from the instance. Its
  security policy names OpenFreeMap and nothing else; the policy of the app does not change, and MapLibre is only read by who wants streets. It is told
  the points and the words of its buttons, nothing of the session.
- **No way is worked out here.** `way` gives the order of the stops; the line between them is straight, and the text says so. The buttons open the whole way in the maps
  that take all its stops (Google Maps up to nine between the ends; Apple Maps and OpenStreetMap between two places), which know the streets, the
  traffic and the timetables.
- **One switch**, `maps`, on by default: the tool and the streets. An answer shared with someone without an account keeps the drawing.

## Consequences
- OpenStreetMap has no ratings, no prices, and closed places stay in it for a while: the tool says so to the model each time.
- If OpenFreeMap stops, the drawing is back with a sentence saying why. Its address is in one place, `packages/maps/src/index.ts`.
- A server of routes chosen by an administrator could draw the real way one day; none is asked today.
