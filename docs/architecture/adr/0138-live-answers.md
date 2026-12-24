# ADR-0138: Views of an answer that read an API, and buttons that send to one

- Status: accepted
- Date: 2026-12-24

## Context

An answer shows data in views (ADR-0093), and the assistant can call the web APIs a person connected (ADR-0089). Joined,
they give a table of today's orders that is wrong tomorrow: the assistant copies what it read into the answer. To see
it again, the person asks again, and pays for a model to copy the same table. And a form can only talk to the assistant,
which then calls the API and asks for approval: three steps for what is one button anywhere else.

Two things must stay true. A key never reaches a page (ADR-0089). And what an API answers, or what a web page the
assistant read told it to write, never acts for the person.

## Decision

- **A view says where its data comes from, and the server reads it.** Fourteen views may have a `source`: a connection by its
  name, a path or a GraphQL document, and `{{/pointer}}` (a JSON pointer) wherever a value goes. `each` writes one item
  per entry of a list. There is no other language: no condition, no script, no address of its own.
- **The page names the view, never what to call.** It sends the view's body as the answer holds it; the server looks for
  exactly that in the answers it wrote to this person for this request, and refuses anything else. A changed page can ask for
  nothing that the assistant did not write.
- **Only what the view shows leaves the server**: the filled view, never the whole answer of the API, nor an address or a key.
- **What an API answers stays data.** It fills values, after the view was checked; the filled view is checked again. It cannot
  open a block of its own, hold a formula, or write what a button says in the person's name (`say`).
- **Reading only reads.** The rule is the one of the assistant's tools (`GET`, `HEAD`, a GraphQL query, the `POST` that a service
  describes as a reading), in the same code (`tools::apis::Caller`), with the same guard of outgoing connections. What the
  person decided for the tool that reads counts too: when they want to be asked, the view waits for their press.
- **Sending is a press of the person.** A `call` belongs to the button of a card or of a form. The first press says where it
  goes and which fields leave, and asks; the next ones do not. A `DELETE` asks every time. The connection must allow
  changes, and a role or a rule that forbids the assistant to change anything there forbids its buttons too. No tool lets the
  assistant press.
- **Only the values of the form leave**: those of the fields the call names, checked against the field (its type, its options),
  besides what the assistant wrote in the call. The audit log keeps the connection, the path and the names of the fields, never
  their values.
- **A list may have changed under the finger.** The press on a card of a live view says when the data on screen was read; when
  the server has another reading, nothing is sent and the view is shown again.
- **What was read is kept with the request** (`answer_live`), so that an old answer still shows something, a chat and an email
  have the data too, and opening an answer again does not always ask. The assistant sets how long it is kept and how often it is
  read again; the person changes both in the view.
- **No reading without an end** (ADR-0127). The server never reads by itself: a page does, while the view is on screen. After a
  failure, the API is left alone for 30 seconds, then twice as long each time, up to an hour, whatever the pages ask; a page
  stops by itself after three failures, and the person can press. Two readings of one view are five seconds apart at least.
- **The assistant sees its mistakes.** The views are read once when the answer is written. A path that does not exist or a value
  that does not fit is told to the model, which corrects its answer once, as for any view.

## Consequences

- An answer is a small screen of the person's own tools, without a line of code to run in the browser. ADR-0139 makes an app of
  one.
- The key, the address and the full answer of the API stay on the server; the page has what it draws.
- An API whose answer needs more than picking values (a join, a sum over all pages) is still read by the assistant, or by an app.
- A view with a source is empty where nobody signed in reads it: an exported text says to open the app.
- `answer_live` holds personal data. It goes with its request, is under the same row security, and is in the backups of a member.

## Alternatives

- **The browser calls the API**: the key would be in the page, and most APIs refuse a call from another site.
- **HTML and scripts written by the assistant in a frame**: anything can be drawn, and anything can be sent. It is what apps are
  for, with their review and their permissions (ADR-0115).
- **An approval for each press**: the approval exists for what the assistant does; here, the person does it. Being asked once tells
  them where it goes.
- **A template language** (conditions, loops, filters): more to learn for the model, more to get wrong, and a language to secure.
