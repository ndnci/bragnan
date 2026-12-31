# Web search and scientific papers

The assistant finds sources with two tools, reads them with another, and looks for places with a last one. Design: ADR-0099, ADR-0280.

| Tool | What it does | What it needs |
|---|---|---|
| **Search the web** (`web_search`) | Asks a search service, up to four searches at the same time, and gives titles, addresses, snippets and dates | A search service, chosen below |
| **Search scientific papers** (`paper_search`) | Asks arXiv, Europe PMC, Crossref, OpenAlex and Semantic Scholar together | Nothing: on by default |
| **Look for places** (`find_places`) | Asks Photon, a search in OpenStreetMap, for an address, a name or a kind of place around another | Nothing: on by default |
| **Read a web page** (`web_read`) | Gives the text of a page, a PDF or an office document at an address, in parts | The capability "browser" of the person's role |

`read_file` reads the person's own documents the same way: PDF, Word, Excel, PowerPoint, web pages and
emails give their text, in parts of 15,000 characters, up to 25 MB.

What these tools bring back is outside content: it never gives the assistant instructions. Once a request
has read some, opening an address that no search and no page of that request gave asks the person first,
since an address the model wrote itself could carry data out in its words.

## Search on the web

A first install offers SearXNG, which needs no key, and the assistant then uses it at once. Choose another
service in **Administration → Connected services → Search on the web**. Without one, the assistant has no web
search (it can still read pages and search papers), and says so when it would need it.

| Service | Key | Notes |
|---|---|---|
| **SearXNG** | none | Free and open source; asks many search engines at once. The one of this server, or another at an address |
| **Brave Search** | yes | Its own index of the web. [Plans](https://brave.com/search/api/) |
| **Tavily** | yes | Made for assistants; gives longer extracts. [Plans](https://tavily.com/) |
| **Exa** | yes | Search by meaning; gives the relevant sentences of each page. [Plans](https://exa.ai/) |
| **Kagi** | yes | Paid accounts only. [API](https://help.kagi.com/kagi/api/search.html) |
| **Firecrawl** | yes | Search made for assistants; gives no dates. [Plans](https://www.firecrawl.dev/pricing) |
| **Perplexity** | yes | Its search alone, without its answers: long extracts, with dates. [API](https://docs.perplexity.ai/api-reference/search-post) |
| **Serper** | yes | The results of Google. [Plans](https://serper.dev/) |

DuckDuckGo is not in the list: it has no search service for programs, and refuses those that read its pages.
SearXNG needs no key either, and asks several search engines.

The form shows only what the chosen service needs, and a service that needs a key is not saved without one.
A key is stored encrypted, like every secret of the settings.

### SearXNG on this server

SearXNG is an optional part of the install. The installer asks for it the first time (`--search` says yes without
the question, `--no-search` skips it), and it can be added at any time:

```sh
./install.sh component add search
```

or **Administration → Server → Optional parts → Search engine (SearXNG) → Install** when the manager runs.
The assistant uses it from then on, unless another service, or none, is chosen in Connected services: what the install
chose is where the setting starts, not a lock. Where it was added
before version 0.7 and never chosen there, the update turns it on.

How it runs:
- a pinned image of SearXNG, read-only, as an unprivileged user, without capabilities, up to 512 MB of
  memory (`BRAGNAN_SEARCH_MEMORY`), about 100 MB in use;
- on the internal network, where only Bragnan reaches it, and on the egress network to ask search
  engines;
- its settings are written at each start: JSON answers on, the limiter, the public mode and the image
  proxy off (only Bragnan asks it), onion search engines left out, and Yahoo, Bing and Mwmbl asked too, which
  SearXNG leaves off by itself;
- `BRAGNAN_SEARXNG_SECRET` is created by the installer.

Search engines see the address of your server, and may limit it if the assistant searches a lot. Some refuse the addresses of
servers from the first search, which is why several are asked. If all of them refuse yours, a [way out](../guide/ways-out.md) lets them see
another address: your home's, for example. **Searches** is on in a new one. For each search, the worker opens a relay to the way out of
the person who asks, which only SearXNG can use, and closes it after. It takes `BRAGNAN_SEARXNG_SECRET` and a single
worker: with several copies of it, SearXNG may ask one that did not open the relay, and find nothing. The searches of a SearXNG you installed
elsewhere go out by its own server. A service with a key above needs no way out.
When none of them answers, the assistant is told which ones and why, and stops searching instead of trying other words.
Wikipedia, Wikidata and OpenStreetMap require a contact: set `BRAGNAN_SEARCH_CONTACT`
(`mailto:you@example.org` or a web page), or SearXNG leaves them out.

To use another SearXNG, put its address in the setting; it must answer JSON (`search.formats` with
`json` in its `settings.yml`).

## Scientific papers

`paper_search` asks five sources, each at the pace it asks for, and merges what they found by DOI or by
title. A source that is down or limited is left out, and the assistant is told which.

| Source | What it covers | Pace |
|---|---|---|
| [arXiv](https://info.arxiv.org/help/api/) | Preprints in physics, mathematics, computer science, biology, finance… | One request every 3 seconds |
| [Europe PMC](https://europepmc.org/RestfulWebService) | Life sciences and medicine, PubMed included | 10 a second |
| [Crossref](https://www.crossref.org/documentation/retrieve-metadata/rest-api/) | The DOIs of nearly every publisher | 1 a second, 3 with a contact |
| [OpenAlex](https://docs.openalex.org/) | Works of every field, with their citations | 100 searches a day per server without a key |
| [Semantic Scholar](https://www.semanticscholar.org/product/api) | Every field, with abstracts | Often refused without a key |

In **Administration → Connected services → Scientific papers**:
- turn it off, if the assistant must not search papers;
- give a **contact address**: Crossref then answers faster, and knows whom to write to;
- give the keys of **OpenAlex** and **Semantic Scholar**, free on their sites, for more searches. The
  Semantic Scholar key must be your own: its terms do not allow using someone else's.

### Credits

The sources ask to be credited when their results are shown:

- Thank you to arXiv for use of its open access interoperability.
- Results from [Europe PMC](https://europepmc.org), [Crossref](https://www.crossref.org),
  [OpenAlex](https://openalex.org) and [Semantic Scholar](https://www.semanticscholar.org).

The assistant gives the address of each paper it cites.

## Places

`find_places` gives the name, the address and the position of real places, so that a [map in an answer](../guide/answers.md#view-map) never
shows a position that the model made up. It asks [Photon](https://photon.komoot.io), a free search in
[OpenStreetMap](https://www.openstreetmap.org/copyright). Only the words looked for leave your server: nothing says who asks.

The public server of Photon accepts [occasional searches](https://github.com/komoot/photon). For the whole instance, Bragnan asks it one
question a second and 500 a day at most, and keeps each answer for a day. For more, run
[a Photon of your own](https://github.com/komoot/photon/blob/master/docs/usage.md) and give its address in
**Administration → Connected services → Search of places**: it may be on your network, and has no limit.

OpenStreetMap knows no ratings nor prices, and rarely says that a place has closed: the assistant looks for those on the web.
**Administration → Features → Maps and places** turns the tool off, with the streets of maps.

## Reading pages

`web_read` opens public addresses only: the egress guard refuses private, local and metadata addresses.
A page is read up to 15 MB; its text comes in parts, and the last part lists its links, so that the
assistant can follow one. Pages that need a sign-in or scripts are for the browser of the
[code sandbox](sandbox.md).

## Variables

Every setting above is in the app. The variables, for an instance set up before its first start, are in
[Settings](settings.md#setting-them-on-the-server-instead).
