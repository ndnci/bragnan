# ADR-0220: Widgets show what the app last saw, and a watch has a session of its own

- Status: Accepted (2026-12-26)
- Completes: ADR-0033 (the phone app, its pairing and its session)

## Context

Asking something should not need to find the app first, and a look at the phone should be enough to know that something waits. Phones have
widgets for that, and an Apple Watch has apps. Both run outside the app: widgets are drawn by the home screen of the phone, a watch is another
computer.

## Decision

### Widgets ask the instance nothing

The refresh token of a phone works once, and using one twice signs the phone out (ADR-0033). A widget that renews the session by itself, in a
moment when the system stops it at will, would end up losing it. So the app leaves in a file what it sees while it is open (how many actions
wait, the dates of the tasks of the next eight days, when it looked), and the widgets draw that, with the time. They work out by themselves which tasks are
for today, so they stay right for a week. They cost the server and the battery nothing.

What is on a home screen is seen by others: titles are not even written in that file unless the person asks for them, and the lock screen never
has any. The file stays out of the backups that phones send elsewhere.

### They are native

A library that draws widgets from React Native components makes a picture of them on Android, and starts the whole JavaScript of the app for each
one. Two small widgets do not need it: they are written with what each system has (`RemoteViews`, WidgetKit), which gives the theme, the
direction of writing, the size of texts and screen readers. Their texts come from the catalogs of the app, written into the native projects when these are made.

### Only a widget opens the microphone

Any web page can open `bragnan://` links. Those of the widgets carry a key made on the phone, which stays on it: without it, a link opens the app and
begins nothing.

### The watch is a device

The phone gives the watch a pairing code, which works once and for ten minutes, never its own tokens. The watch trades it for a session, kept in its keychain,
and talks to the instance directly, also when the phone is far. It is in the list of devices, where it is signed out like any other. It checks that the
instance that answers is the one the phone knows.

It asks and gives the answer. An action that needs a yes is answered on the phone: a wrist is too small to show what one agrees to. It looks at
a request for some minutes, then says to look again later.

## Consequences

- On by default (`phone_widgets`): nothing is on a home screen or on a watch until the person puts it there.
- A widget may be late: it says of when it is. Notifications are what tells at once.
- The iPhone widgets and the watch are experimental: they are compiled at each change of the app, and were not tried on real devices yet.
- A development package, `@bacons/apple-targets`, adds the two parts to the iPhone project. The app group is the one the share sheet already needs.
- There is no app for watches with Wear OS: their notifications come from the phone.
