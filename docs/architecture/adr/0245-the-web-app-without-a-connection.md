# ADR-0245: The web app opens by itself, and without a connection

- Status: accepted
- Date: 2026-12-29
- Amends: ADR-0033 (the phone app, which was the only one to work without a connection)

## Context

People add the web app to the home screen of their phone. It looked like an app and was a web page: each opening asked the server for the
page before anything was drawn, and without a connection the browser showed its own error. The service worker only showed notifications.

Two causes of the slow opening were measured on 2026-12-29, on an instance on the Internet. The page weighed 839 KB, 245 KB compressed, because
all the texts of the app were inside it, and could not be kept since it is made for each visitor. It took 0.8 to 0.9 s to arrive,
of which 0.4 s before its first byte.

## Decision

- **The texts are a file like the others.** The page names it, the browser keeps it until the next version.
- **A device keeps the page and its files.** The app asks for its home page without anything of the person in it (`x-bragnan-shell`) and puts it, with
  the files it names, in the caches of the browser. The service worker answers the home address with it at once; any other address asks the
  server first and falls back on it. The app then reads the server, as before.
- **A device keeps copies of what was read**, in IndexedDB. They are made where the app reads the server (`lib/offline/copies.ts`), not in the
  service worker: the screens, the errors and the rights stay the same, and a copy is only given when nobody answers. A refusal is never
  hidden behind a copy.
- **What may be kept is a closed list of addresses** (`lib/offline/paths.ts`): the home screen, requests and answers, tasks, goals,
  automations, calendar, notifications, the names of the files. Never the vault, the bank, health, keys, sessions, the administration, the
  contents of files. A private request is recognised in its answer, and what is beside a request is only kept once the
  request itself is known not to be private.
- **On in the installed app, off in a tab.** A tab may be that of a computer others use. A switch, in Profile, changes it for this device.
- **An administrator can turn it off for everyone** (`offline_copies`, on by default): each device then forgets what it had the next time it
  opens Bragnan with a connection.
- **Copies end**: 30 days without being read again, 800 of them at most, all at once when the person signs out, when the session is refused, when somebody
  else signs in, or when the switch is turned off.
- **A little is read ahead**, once an hour at most and one address at a time: the lists, and the latest 20 answers.
- **It is said.** Without an answer of the server, a line gives the date of what is on screen. In a window, the same line says when something
  was not kept, and a screen this device has no files of says that it needs the connection: it opens by itself once it is back. Lists are asked for
  even when the device says it is not connected (`networkMode: "offlineFirst"`), or their copies would never be read.
- **The screens kept are loaded from one place** (`components/panels/everyday.ts`). Another `import()` of the same screen comes in other files, which
  were not on the device: the screens did not open without a connection, found on 2026-12-29 by opening them.

## Not chosen

- **Sending later what is asked without a connection.** A request may no longer make sense an hour later, and it can cost money. What was written stays
  in the message box, and the person sends it.
- **Caching the API in the service worker**: it would not know who is signed in, and a mistake there would outlive the version that made it.
- **Encrypting the copies with a key kept beside them**: it protects from nothing. The lock of the device does, as for the mail and the photos on it.
- **Showing a copy because the connection is slow**: nobody could tell an old list from a new one.

## Consequences

- The page kept has the same script nonce each time it opens from the device. It holds no data of anybody, so there is nothing in it that
  somebody else could have written; its policy is otherwise the one the server sent.
- After an update, the first opening may still show the page of the version before; it is replaced within seconds, or at the next opening
  when something is being written.
- A new address that people would look for without a connection has to be added to the list, on purpose. A test refuses
  those whose name tells of a secret.
- A browser may erase all of it by itself when the device lacks room: nothing here is the only copy of anything.
