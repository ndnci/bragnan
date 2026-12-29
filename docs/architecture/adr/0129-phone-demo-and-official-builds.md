# ADR-0129: A demo inside the phone app, and its official builds

- Status: accepted (the Android file, its key and the build number: [ADR-0246](0246-the-android-app-in-each-release.md))
- Date: 2026-12-23

## Context

The phone app (ADR-0033) shows nothing without an instance: a person who installs it from a store and has no server sees
a screen that asks for a code. The people who review apps for Apple and Google are in the same place, and both stores ask for a
way to use the whole app. A pairing code works once and lives a few minutes, so none can be given to them.

ADR-0033 left official builds out. They are now wanted, on the App Store, on Google Play and as a file to download.

## Decision

**The demo of the web (ADR-0047) is in the app.** The screen that pairs the phone offers to try it. The other way, a public instance
for reviewers, was ruled out: it is a server to keep up and to protect for ever, open to anyone, and a review fails the day it
is down.

- **One engine.** What answers in place of the API is `packages/demo/src/engine.ts`, without anything of a browser. The web puts it
  behind `fetch` and `EventSource`; the phone gives it to an ordinary session, whose instance is kept in memory only. The
  screens do not know that they are in the demo, but for the few things that say it.
- **It never mixes with an instance.** The address of the demo's instance cannot exist (`.invalid`), nothing of it is written on
  the phone, and the instances of the phone are untouched. Closing the app leaves it.
- **The way out is on every screen**, at the same place, and leads to the instance of the phone, or to the pairing.
- **What it cannot do says so**, as on the web: nobody takes the demo for a broken app.
- **The recording is an input of the build, never a file of the repository**, as for the web. It comes from the `screenshots`
  branch. A development build without it has no demo; a build for a store stops.

**Official builds are made with EAS Build**, with the profiles of `apps/mobile/eas.json`: iOS cannot be compiled outside macOS, and EAS
keeps the signing keys. They are started by hand, by a maintainer: no workflow holds a key of a store, and no release waits for
one.

- **The identifier is `com.bragnan.app`**, on both systems. It can never change once an app is published. The example apps keep
  theirs.
- **iPhone only at first**: iPads run it as an iPhone does. A layout for the iPad can come with a later version; the App Store
  does not let an app take the support back.
- **Pull requests compile it** for both systems (`.github/workflows/mobile.yml`), only when a file of the app or of a package it is
  made of changes, and outside the required checks: the others do not wait.

## Consequences

- A change to `packages/demo` has to be looked at in both apps.
- The recording follows `main`, and the app of a store is older: a read the demo does not know is empty, and a recording
  of another version is not offered.
- Reviewers see fictional data, and no real model answers them.
