# ADR-0140: The assistant proposes the setting that is in its way, and a click does the rest

- Status: accepted
- Date: 2026-12-24
- Amends: ADR-0091 (features on request), ADR-0111 (the assistant knows Bragnan)

## Context

The assistant knows where each setting is (ADR-0111) and asks for nine features that are off (ADR-0091). For all
the rest, it explained: "open Administration, then Limits, then…". Somebody whose file is too large, or whose web
search is not set up, had to find the screen, understand it, and come back. Somebody who is not an administrator had
to write to one. Telling who may decide had a mistake too: those notified of a feature were the ones who may turn
features of the sandbox on, not the ones who may set up that feature.

## Decision

- **A proposal is a setting of the catalogs and its values**, a feature, or a part of the server to install. Never
  free text, never a key. Values are checked as the screen checks them, when they are proposed and again when they
  are accepted.
- **A list is only added to.** Who proposes may not know what is in it: what is proposed joins what is there, and
  nothing is ever taken out by a proposal.
- **The assistant only keeps it** (`propose_setting`). It changes nothing, sends nothing and asks no approval. A
  card under the answer shows the value now, the new one, and why. The click of the person calls the code of the
  screen: the same checks, the same password, the same line in the audit log. The assistant has no way to that click.
- **Each setting says what accepting does** (`Unit::accept`): apply it, ask for the password first, or open its form
  filled in, for the person to type the key. A setting nobody decided about opens its form. A test lists them all.
- **Some are never proposed**: single sign-on, the catalogs and publishers whose code is trusted, the proxies that
  are believed, and calls from the chat to any address. The assistant gives the way to their screen.
- **After outside content, less is filled in.** A page or an email may be behind what the model writes: once the
  request has read one, no address, no list and nothing that asks for a password is proposed. What still is says
  that outside content was read.
- **What is on screen never changes under a click.** Other values are another proposal, and the card before goes.
- **What a role does not cover is sent to those whose role covers it**, if the person wants. They have the same card
  in their inbox, and the person is told of the answer, with a way to go on with the request. The value a setting has
  now is not shown to someone who may not read it.
- **One table** (`proposals`) takes the place of `feature_requests`. Its rows are moved there, and those notified are
  now the ones who may set up what is asked for. The database lets people read their own, lets those whose role
  covers a request read and answer it, and refuses that anyone accepts what their role does not cover.
- **Everywhere** (ADR-0111): the web app, the phone app, and the terminal, after an answer and in
  `bragnan inbox --answer`.
- **A part to install, asked for with `request_feature` by an administrator, is that card too.** The tool used to refuse and
  name the other one: a small model stopped at the refusal and gave a link. The call changes nothing, so it is not put to
  the person first (`Tool::only_shows_a_card`); after outside content it still gives the way to the screen only.
- **A search says when there is nothing** (tried with a real model, 2026-12-25). `find_settings` gave the whole catalog when no
  word fitted, with what was looked for at its end, and the model searched again until its request was stopped. It now
  gives the best few first, says that nothing else fits, and what Bragnan has no setting for, such as open registration,
  is said where it is looked for.

## Considered

- **Letting the assistant change it once the person agreed**, as `change_instance_setting` does. It stays for what an
  administrator asks for in so many words. For the rest, an approval stops the request until somebody answers, and
  cannot be sent to somebody else.
- **A link that opens the screen filled in.** The values would be in an address that anyone could write in a page or
  an email.
- **Proposing single sign-on with only its key missing.** One click too fast would decide who signs in.
