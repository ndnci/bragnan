# ADR-0143: A desktop app that opens the instance

- Status: accepted
- Date: 2026-12-24
- Completes: ADR-0033 (pairing), ADR-0113 (the terminal)

## Context

Bragnan in a browser tab is one tab among others: no icon by the clock, no shortcut that works from anywhere, no
notification once the tab is closed. The access to the person's computer and the wake word need a program there too.

An interface written again for the desktop would always be behind the web one, and an app that carries its own copy of the
web interface would have to match the version of every instance.

## Decision

### The window shows the instance itself
`apps/desktop` is a Tauri 2 app. Its window opens the address of the instance, so the interface is always the one of the
server, with its cookies, its content security policy and its API unchanged. GPUI and the other native toolkits cannot show
it. Several instances can be connected; each has its own window and its own storage.

### The page has no way into the computer
The page of an instance gets **no native command at all**: its window is in no capability of Tauri, capabilities cannot be
added while the app runs, and `window.__TAURI__` does not exist. On Linux, Tauri cannot tell a frame from the page that
holds it, a capability given at run time cannot be taken back, and a flaw of 2026 (GHSA-w28w-mhc8-qvjv) let a page without
one read what was meant for others: no command is the only rule that needs no trust. Tauri older than 2.11.6 is refused.

What is native (the icon by the clock, the shortcut, notifications, starting with the computer, updates) is on the Rust side,
which talks to the instance as a paired device. Rust may tell the page something, such as "listen now". The page asks
Rust for nothing. It says five words, about the phrase that wakes Bragnan (ADR-0146): it asks for the microphone, it listens,
it is paused, it does not listen, the phrase was heard. Each is an address that the window refuses to go to, with a secret given to the page and not
to its frames. The most an instance gets from them is its own window in front, while it listens.

The window stays on the origin of the instance. Any other address opens in the person's browser.

### Connected from the browser, once
1. The person types the address of their Bragnan in the only page the app carries, or clicks a link that gives it.
2. The app checks the signed document of the instance (Ed25519, as the phone does) and opens the person's browser on it,
   where they are signed in already, or sign in as they always do.
3. There, **Connect this computer** makes a pairing of the new kind `desktop`, and its `bragnan://pair` link comes back to the
   app. The code can also be typed by hand.
4. The app trades it for a device session, then asks the instance for the session of its window.

The window's session is a web session, made by `POST /api/v1/auth/window` for a device session of the kind `desktop` only.
The app puts its cookies in the window; no token is ever in an address. It belongs to the device: closing the device in
My Bragnan, Devices closes the window too.

Signing in inside the window was the obvious way, and does not work for everyone: Google refuses to sign people in inside an
app, and the web engine of Linux has no passkeys.

The `bragnan://` link of a pairing asked by the app carries nothing another program could use: the app sent the hash of a
secret when it opened the browser, and the code is accepted only with that secret. A link the app did not ask for never
connects by itself: it fills in the page, and the person decides.

### One code for the programs of a computer
Pairing, the file of tokens and the calls to the instance come from the terminal, moved to `crates/paired`, which both use.

### Notifications
The app asks every half minute what is new (`GET /api/v1/notifications/computer`), a light request that needs no end, and
shows it as the notifications of the system. The instance decides what: the kinds and the quiet hours of the push
notifications of the person, and nothing of a silent subject. A click opens what it is about.

### The shortcut
On Windows, macOS and X11 the app takes the keys. On Wayland no program can: the system does it, asks the person once, and
its settings change them (the global shortcuts of the desktop portal). Where nothing offers it, the app says so.

### A workspace of its own
`apps/desktop/src-tauri` has its own lock file, like `runtimes/js`: it needs the window libraries of the system, which the
server, its images and most contributors do not have. It builds in `target/desktop`. Its rules for dependencies accept what
Tauri needs on Linux, the GTK 3 bindings that nobody maintains any more; a vulnerability is refused as everywhere.

### Without a signature at first
The files for Windows and macOS are not signed by their makers' programs yet: the download page says exactly what the system
shows and how to open the app. The updater checks a signature of ours in every case. Signing later changes nothing else.

### Updates
The instance says which version it has; a later one than the app's is shown, and nothing is asked of any other server. When the
person presses **Update now**, the app reads `bragnan-desktop-updates.json` in the latest release, downloads its own kind of
file, checks it, installs it and starts again.

- The signature (Ed25519, minisign) is made with a key of its own, `BRAGNAN_DESKTOP_SIGNING_KEY`, whose public half is in
  `tauri.conf.json`. It covers the version too (`requireSignedVersion`): an old file cannot be presented as a new one.
- The key is given to one step of the release, which only signs (`scripts/desktop-updates.mjs`). The jobs that build the app
  run the code of hundreds of dependencies, and never have it. The step checks each signature with the public half before
  anything is published.
- A `.deb` or `.rpm` package is installed by the system through `pkexec`. The updater of Tauri asks for the password in a window of
  its own when that fails, and gives it to `sudo`: the app does not use it, because it must never see a password.
- Losing the key means that the apps people have cannot update themselves any more: they install the next one by hand.

## Considered

- **Native commands for the page, limited to the origin of the instance.** Convenient, and one mistake of an instance, or
  one flaw of the web interface, would then reach the computer.
- **Electron.** Carries a whole browser, ten times the size, and its updates to follow.
- **An installed web page (PWA).** Already possible. It has no icon by the clock, no shortcut from anywhere, and cannot give
  access to the computer.
