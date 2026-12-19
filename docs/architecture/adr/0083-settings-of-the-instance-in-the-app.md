# ADR-0083: Settings of the instance in the app, without a restart

Status: Accepted · Date: 2026-12-19

## Context
Connecting Google, adding a Telegram bot or changing the size of the trash meant editing a file on
the server and restarting two services. The app could only say which variable to set. Some of these
variables had no effect at all with the official compose file, which did not pass them. Outgoing
email (ADR-0061) showed what people expect: a form, checked, used at once.

## Decision
- **One catalog** (`crates/settings/src/catalog.rs`) lists every setting an administrator changes in
  the app: services people sign in to, single sign-on, chat apps, limits, network and trust. Each
  stands for a variable. The screens, what is saved and what is read all come from it.
- **The configuration is read as before**, from a lookup by name: the environment first, then what is
  saved. The same parser and the same checks apply to both, and no other code knows where a value
  comes from.
- **The environment wins**, per setting (all the fields of a service together, so that a secret is
  never paired with somebody else's client ID). The app then shows it read-only, with the variable.
  A variable holding its default, or empty, is not set: compose files used to pass one for each.
- **Checked before it is saved**: by the parser, then by the service itself (a token request that a
  right secret passes, the bot's own name, the provider's configuration). A service that does not
  answer is not a wrong secret, and the message says which it was.
- **Secrets are sealed** by the vault (`instance.option`), re-sealed when its key changes, never
  returned. A saved secret is kept only while it is for the same client, issuer or number: changing
  that asks for the secret again, so nobody can send it elsewhere.
- **Written only by administrators**, through a database function that checks it; the application
  role cannot read the table. Single sign-on and network settings also ask for a recent sign-in or
  the password, because they decide who gets in and what can be reached. The audit log has the
  setting's name and who changed it, not the values.
- **No restart.** Saving notifies every process through the database (`LISTEN`/`NOTIFY`). The API
  builds its state again and swaps its routes: requests under way finish with the old ones. The
  worker starts a new generation of its runners and lets the old one finish its jobs, sharing the
  same slots; the Telegram poller hands over its lock. A notification that was missed (a database
  restart) is noticed by comparing versions when the connection comes back.
- **A saved setting never keeps Bragnan from starting.** One that is no longer valid, or that the
  vault cannot open, is left out and the log says which.
- **A hosting service keeps what is its own.** When one runs the instance, single sign-on, limits and
  network settings are shown and cannot be changed there: they cost it space and load, or open its
  network.

## What stays in the environment
What is needed before the database can be read (its address, the master key, the mode, the public
address, the listeners) and what decides what runs or is trusted on the machine (the sandbox, the
voice service, the antivirus, the manager, the release list and its key, unsigned apps, the registry
served here). An administrator's account in the app must not be enough to run code on the server.

## Alternatives
- **Writing the `.env` file from the app**: needs the engine's socket or the host's files, which the
  core never has, and a restart.
- **Reading the database each time a value is needed**: every module would have to know about it, and
  clients (connections, rate limits) would still have to be rebuilt.

## Consequences
- A new setting is one entry in the catalog, its texts and its place on a screen.
- The manager accepts any version of the signed release list newer than the installed one: the channel
  is chosen in the app, which decides what is offered.
- Commands of the CLI that need the configuration read the saved settings too, when the master key is
  there.
