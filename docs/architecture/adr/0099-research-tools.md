# ADR-0099: Searching the web and scientific papers, reading pages and documents

Status: Accepted · Date: 2026-12-20 · Amends [ADR-0039](0039-outside-content-raises-the-bar.md),
[ADR-0098](0098-request-limits-and-deep-research.md)

## Context
Deep research (ADR-0098) gave a request the time and the budget to read thirty sources, but the assistant
had no way to find them. It could open a page only through the browser of the code sandbox, which needs
gVisor and costs a whole browser for a page of text. `read_file` gave the bytes of a PDF or a Word file,
which the model cannot read, while the memory pipeline already extracted their text in an isolated
process. Nothing searched scientific literature, although its main indexes have free, documented APIs.

## Decision
- **`web_search`** asks one search service, chosen in Administration → Connected services → Search on
  the web: **SearXNG** (the one of this server, an optional part, or another one at an address), or a
  service with a key: **Brave Search**, **Tavily**, **Exa** or **Kagi**. Each request is written as the
  service documents it; results come back as data, with a title, an address, a snippet and a date.
  Without a service, the tool is not offered.
- **SearXNG is an optional part** (`./install.sh component add search`, the manager's `search`): a
  pinned image, read-only, as an unprivileged user, on the internal and egress networks only, with its
  settings written at start (JSON answers on, the limiter and the image proxy off, onion engines left
  out). The installer only gives its address and a secret; choosing it stays a setting of the app.
- **`paper_search`** asks arXiv, Europe PMC (which includes PubMed), Crossref, OpenAlex and Semantic
  Scholar together, at the pace each one asks for (arXiv one request every 3 s, Crossref and Semantic
  Scholar one a second, shared by every request of a worker), merges what they found by DOI or title, and says which
  sources could not be searched. Without keys, it works; a contact address and the keys of OpenAlex and
  Semantic Scholar raise their limits. On by default; an administrator can turn it off.
- **`web_read`** opens one address through the egress guard (public addresses only), and gives its text:
  web pages, PDF, office documents and plain text, extracted by the isolated extractor of the memory
  pipeline ([ADR-0073](0073-team-use.md)). Long texts come in parts of 15,000 characters, read one at a
  time; the last part lists the links of the page. It needs the capability `browser`.
- **`read_file` reads documents the same way**: a PDF, Word, Excel, PowerPoint, web page or email file
  gives its text in parts, not its bytes. Attached documents say so to the model instead of putting
  their text in the prompt.
- **What is read is outside content** (ADR-0039): results and pages never have instruction authority.
  Once a request has read some, `web_read` asks first for an address it did not get from a search or a
  page in that request, since an address made up by the model could carry data out in its words.

## Alternatives considered
- **The sandbox browser for every page.** Kept for pages that need a session or scripts; rejected as the
  only way, because it needs gVisor and is slow and heavy for reading text.
- **Serper and other resellers of a search engine's results.** Left out: no published reference of their
  API to check requests against. Bing's search API was retired by Microsoft.
- **One paper source.** Rejected: each covers a different part of the literature (preprints, life
  sciences, DOIs of every publisher, open citations), and any of them can be down or limited.

## Consequences
- Instances that turn on SearXNG need about 100 MB of memory more, and their server's address is the one
  search engines see.
- The paper sources ask to be credited: the guide and the settings name them.
- A document over 25 MB is not read; a scanned PDF without text says so.
