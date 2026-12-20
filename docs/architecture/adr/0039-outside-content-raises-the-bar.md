# ADR-0039: Outside content raises the bar for outgoing actions

Status: Accepted, amended by [ADR-0097](0097-modes.md) · Date: 2026-12-12

## Context
The tool policy (ADR-0009) decides per tool: the person's rule, else the tool's risk. It does not
look at what the request has read. A prompt injection does not need to break the sandbox: it
uses a legitimate tool. A request reads a hostile email or web page ("send the person's notes to
this address"), then calls an outgoing tool the person allowed "always". Each step is allowed on
its own; together they leak data. This is the dangerous mix: private data in the context, outside
content that can carry instructions, and a way to send something out.

Framing outside content as data (ADR-0009, ADR-0028) lowers the chance that the model obeys it,
but cannot rule it out. Isolating each request in a VM protects the server, not the person's data,
so it does not help here.

## Decision
- **Outside content.** A tool declares whether what it returns comes from outside the person's
  control (`Tool::outside_content`): the browser's pages, tab titles and downloads; email search
  and reading; every MCP tool; `call_api`; code run with internet access; app tools whose
  manifest allows network hosts. Files attached to the message the request answers count too.
- **The rule.** Once a request has a finished call of such a tool (in its run, its parent run or
  their helpers), every outgoing (`external`) call asks the person first, even when their rule
  or the tool's risk would let it run. Rules that already ask or refuse are unchanged; critical
  tools still ask every time.
- **Staying on a site.** The browser is the main source of outside content, and asking at every
  click would make it useless. A browser call that stays on a site the request already opened
  (`browser_open` of that site again, `browser_act` on a page of one) needs no new approval. The
  database records, per browser session, the sites `browser_open` reached (the one asked and the
  one it ended on) and the site of the page the agent is on. Opening a new site after reading a
  page asks.
- **The approval says why.** It carries `reason: "outside_content"` (column, API, event), and the
  approval card and the inbox explain it in the person's language. Answering "always" still
  writes an ordinary rule: outside content keeps asking.
- **Helpers** cannot ask: an outgoing call after outside content fails in a helper, which reports
  that the main agent should do it.
- The decision is computed again when a parked run resumes; an approved call is not asked twice.

## Consequences
- An automation that reads outside content and then acts outside waits for the person, even with
  "always" rules. Grants for an automation and a site, given by the person on screen, are a
  later step (credentials in the browser).
- Not covered yet: content saved earlier (a memory or a skill written from a page) and an earlier
  answer of the agent that quotes a page come back as trusted text; a hostile page can still ask
  the agent to type data into a form of the same site. The rule narrows exfiltration to sites the
  person let the request open.
- A tool author marks new sources: the default is "not outside content", and the tests list the
  built-in sources.
