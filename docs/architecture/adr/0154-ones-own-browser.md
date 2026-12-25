# ADR-0154: One's own browser

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0026 (network access through a filter), ADR-0137 (ways out), ADR-0153 (the browser is chosen)

## Context

Some sites refuse every browser that runs on a server: it is the address they do not want, not the browser. Many people have
a computer at home whose address is welcome everywhere, or pay for a service that rents browsers. Both can be driven from
elsewhere (the Chrome DevTools Protocol, CDP), and Bragnan could not use them.

## Decision

- **`own` is one more choice** in the list of ADR-0153, with an address. The driver is the same one, in the image of the
  text browser, the smallest: no browser is started there.
- **The driver reaches that address and nothing else.** The network of its session has one destination, public or private,
  instead of the sites allowed. Playwright does not use a proxy to reach a browser: a bridge in the driver goes through
  the one of the session.
- **The pages go round the egress filter**, and nothing on the server can change that. The driver therefore applies what
  the filter would have: the sites allowed by the sandbox and by the instance, and no private address, whether written as
  an address, as a name of a local network, or behind a public name (the address each page really came from is looked at
  before it is read). It relies on that browser telling the truth, and does not see live connections
  (WebSocket): the documentation says that it is weaker.
- **A private window for each request.** What its owner has open there is neither read nor changed, and nothing stays when
  the session ends.
- **It is said before it is chosen**: whoever runs that browser can see the pages and the sign-ins of everyone's
  assistant. Only an administrator chooses it, on its screen; the assistant cannot, and only gives the way there.
- **The address is a secret as a whole**: services put their key in it. The app shows the host and the port. On the
  Internet it has to be encrypted (`wss`, `https`); in clear it is accepted on a private network only.
- **Nothing takes its place.** When it does not answer, the assistant says so. A person who chose a way out for the browser is
  told that it does not apply, instead of going out by another way without knowing.
- **What it cannot do is said**: files it downloads stay on its computer.
- **Apps are photographed by a browser of the sandbox**, never by this one: what people write is not sent there.

## Considered

- **A tunnel made by Bragnan** to somebody's computer. The tunnels of ADR-0137 are how a server goes out by another network,
  and the desktop app could one day carry this port. Today, a private network or an SSH tunnel does it, and the guide has
  the commands.
- **The ordinary profile of that Chrome**, with the sessions of its owner. Every member of the instance would act as that person,
  and Chrome itself no longer allows it on the usual profile.
- **The installer's question.** It has no address to give at that time; the app asks for it.

## Consequences

- An old controller does not know `own`: it answers that the sandbox has no such browser.
- What is checked in the driver has its tests in `services/browser/test/engine.test.mjs`, and against a real browser on
  another network in `crates/sandbox/tests/browser.rs`.
