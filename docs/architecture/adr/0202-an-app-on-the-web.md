# ADR-0202: An app on the web

- Status: Accepted (2026-12-26)
- Completes: ADR-0139 (apps made from answers), ADR-0158 (an answer shared by a link)
- Uses: ADR-0157 (features and their switches), ADR-0096 (what a role allows), ADR-0127 (Bragnan never exhausts its own server)

## Context

An answer kept as an app is a page with sliders, tables and charts that works by itself. Only people with an account on the instance can open
it. A link to an answer shows a copy for 90 days at most, with its question and in the frame of a conversation: it is made to show what was
answered, not to give a tool to a class, a club or customers.

## Decision

**The page of an app gets an address**, `/p/<name>-<10 letters>`, that anyone opens without an account. The address is given to people, so it is
readable and stays the same; its end is random, so that nobody finds it by trying names. It stays until its owner takes it off, and search engines are
told not to index it.

**Only an app that is a page**, made from an answer (`page` in the manifest). An app that is a program has a screen that asks its tools for everything:
opening it to strangers would let them run it as its owner.

**Visitors see a copy**, made when the owner puts it there. An update of the app changes nothing on the web until they say so: an app can come from a
catalog, and its author does not decide what the owner shows to others.

**Nothing leaves from a visitor.** What a button would have sent, and where, is taken out before the page leaves the server.

**What the page reads from the owner's services is left out, unless they choose to show it.** Then the server reads it as it does for them, with
their connection, under their rules, and gives visitors the values of the views and nothing else: no address, no name of a connection. A view asks
nothing that a visitor chose, since what it reads is written in the page. The values are kept 5 minutes at least, whatever the page says, for all visitors
together; a service that fails is left alone longer and longer, as for its owner. A thousand visitors cost one call.

**A password is optional**, and is that of the page. It is stored as an Argon2id hash. Once it was given, the browser keeps a pass made
from that hash, for the time of the tab: another password makes it useless. Tries are counted by address of the visitor.

**Off by default, and sensitive**: it opens the instance to people without an account. It needs a role that may share by link. The assistant knows it and
proposes it; it never puts a page there itself.

## Not done

- No form that sends to the owner. It would need a limit for each visitor, a filter for abuse and a place where answers wait. The owner can link to a form
  service from the page.
- No domain of its own for a page. It is under that of the instance, with its strict content policy.
- No page indexed by search engines, and no statistics but a count of openings.

## Consequences

- The page of an app must keep drawing without an account: `Outside` in the web app is tested with it.
- A page for a class that opens it from one network is not stopped: 60 openings a minute for one address, more than for a sign-in.
- Uninstalling the app takes its page off (`ON DELETE CASCADE`). Turning the app or the feature off closes it, and turning it on again opens it.
