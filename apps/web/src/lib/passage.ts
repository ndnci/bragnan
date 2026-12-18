/**
 * The text of a found passage, as a search result shows it: without its Markdown heading lines
 * (the document and section are named above it), around the first word of the query it holds,
 * and short enough to read at a glance.
 */

const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** The words of a query worth finding and highlighting (two letters or more). */
export function queryWords(query: string): string[] {
  const seen = new Set<string>();
  for (const w of query.split(/[^\p{L}\p{N}]+/u)) if (w.length >= 2) seen.add(w);
  return [...seen];
}

/** The passage's body text: heading lines out, blank lines squeezed. */
export function body(content: string): string {
  return content
    .replace(/^#{1,6} .*$/gm, "")
    .replace(/\n{2,}/g, "\n")
    .trim();
}

/**
 * Up to `max` characters of the body, starting a little before the first query word it holds
 * (or at its start when it matches by meaning only), cut between words, with "…" where cut.
 */
export function excerpt(content: string, query: string, max = 320): string {
  const text = body(content);
  if (text.length <= max) return text;
  const folded = fold(text);
  const hits = queryWords(query)
    .map((w) => folded.indexOf(fold(w)))
    .filter((i) => i >= 0);
  const first = hits.length ? Math.min(...hits) : 0;
  let start = Math.max(0, Math.min(first - Math.floor(max / 4), text.length - max));
  if (start > 0) {
    const space = text.indexOf(" ", start);
    start = space >= 0 && space < first ? space + 1 : start;
  }
  let end = Math.min(text.length, start + max);
  if (end < text.length) {
    const space = text.lastIndexOf(" ", end);
    if (space > start + max / 2) end = space;
  }
  return `${start > 0 ? "…" : ""}${text.slice(start, end).trim()}${end < text.length ? "…" : ""}`;
}
