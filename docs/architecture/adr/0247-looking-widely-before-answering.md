# ADR-0247: Looking widely before answering

- Status: Accepted (2026-12-29)
- Amends: ADR-0099 (research tools)
- Uses: ADR-0235 (the sources of an answer), ADR-0237 (an answer checked before it is given)

## Context

Somebody asked which drinkable pouches for a baby are sold without additives. Bragnan searched sixteen times in three minutes, only for the brands
the model already knew, in one language, and opened three pages, none of which was the page of a product. It answered that it had checked them one by one, and that
almost none existed. Another assistant found one in a minute. Asked "don't you know this brand?", Bragnan found it at once.

Two things were wrong. It looked for names, and a name brings back only itself: what a model does not know stays unknown. And it said "checked" of what it
had only seen in results. Nearly all of the time went into calls of the model, one for each search.

## Decision

**Several searches in one call.** `web_search` takes `queries`, four at most, made at the same time. Each page is given once, by the first search that found it.
When one fails, the others count. `query`, one alone, is still understood.

**How to look is said once, in the instructions**, whenever the web can be searched: general words before names, the languages of the places where the thing is made
or sold, the reference site or the public database of the field, then the page of the thing itself. When what was found does not answer, it goes on by itself, within the
limits of the request. It never says that something does not exist: it says that it did not find it, and where it looked.

**What was opened is counted by the program.** Each answer of `web_search` ends with the number of pages the request really opened, read from what its tools did (ADR-0235), never from what
the model says. "Checked" is for what an opened page says.

## Consequences

- One call of the model instead of up to four, for the same number of searches: a search service that counts them counts as many.
- The instructions are a little longer; they are in the part the provider keeps, so they cost almost nothing from one call to the next.
- A small model may still not follow them. **Check before answering** (ADR-0237) and a deep research (ADR-0098) remain for what matters.

## Rejected

- *A list of sites for each field, in the program.* There is always a field that is not in it, and sites change.
- *Searching again by force when an answer says that nothing was found.* A program cannot tell that in every language, and sometimes nothing is the right answer.
- *Opening every result by itself.* Slow, and most of them are of no use.
