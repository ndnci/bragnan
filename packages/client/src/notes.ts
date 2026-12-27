/**
 * Notes that name each other, and what is written beside files (ADR-0218): `[[Trip to Porto]]` in a Markdown file leads to
 * the file of that name. The server says where a name leads (`crates/files/src/notes.rs`); here is what the apps need to
 * write one and to show it.
 */

/** Characters of one comment, and of the words it is about (`crates/files/src/comments.rs`). */
export const MAX_COMMENT = 4000;
export const MAX_QUOTE = 500;

/** The type of the files whose names between double brackets are links. */
export const isNote = (mime: string) => mime === "text/markdown";

/** A file's name as it is written between the brackets. */
export const noteName = (file: string) => file.replace(/\.(md|markdown)$/i, "");

/** What two names are compared by: `note_key` of the database. */
export const noteKey = (name: string) => noteName(name.trim()).normalize("NFC").toLowerCase();

/** What `[[Name#Heading|words]]` leads to, and what is shown of it; null when it names nothing. */
export function noteLink(inner: string): { name: string; label: string } | null {
  const bar = inner.indexOf("|");
  const target = (bar < 0 ? inner : inner.slice(0, bar)).replace(/\\$/, "").trim();
  const path = target.split("#", 1)[0]!;
  const name = path.slice(path.lastIndexOf("/") + 1).trim();
  if (!name || name.length > 255) return null;
  const label = bar < 0 ? "" : inner.slice(bar + 1).trim();
  return { name, label: label || target };
}

/** The name being written at `at`: where it starts, and what there is of it. Null outside of brackets. */
export function writingName(text: string, at: number): { from: number; words: string } | null {
  const line = text.lastIndexOf("\n", at - 1) + 1;
  const open = text.lastIndexOf("[[", at - 1);
  if (open < line || open + 2 > at) return null;
  const words = text.slice(open + 2, at);
  if (/[\][|#]/.test(words)) return null;
  // An odd number of back quotes before: this is code.
  if ((text.slice(line, open).match(/`/g)?.length ?? 0) % 2) return null;
  return { from: open + 2, words };
}

/** The change that writes the chosen name, its brackets closed. */
export function chosenName(
  text: string,
  at: number,
  name: string,
): { from: number; to: number; insert: string } | null {
  const writing = writingName(text, at);
  if (!writing) return null;
  // What follows the cursor in an already closed link is part of it.
  const rest = /^[^\][|#\n]*(?=[|#]|\]\])/.exec(text.slice(at))?.[0] ?? "";
  const closed = /^(?:\]\]|[|#])/.test(text.slice(at + rest.length));
  return { from: writing.from, to: at + rest.length, insert: noteName(name) + (closed ? "" : "]]") };
}

/** Selected words as a comment keeps them; empty when there is nothing to quote. */
export function quoted(selection: string): string {
  const words = selection.replace(/\s+/g, " ").trim();
  return words.length > MAX_QUOTE ? `${words.slice(0, MAX_QUOTE - 1).trimEnd()}…` : words;
}

/**
 * Where the quoted words are in the pieces of text of a page, whatever its line breaks: the first piece and the last, with
 * the places in them. Null when they are not there any more.
 */
export function findQuote(
  pieces: readonly string[],
  quote: string,
): { from: [piece: number, at: number]; to: [piece: number, at: number] } | null {
  const wanted = quote.replace(/…$/, "").replace(/\s+/g, "");
  if (!wanted) return null;
  // Compared without their spaces: a paragraph and the next touch in one text and not in the other.
  let packed = "";
  const places: [number, number][] = [];
  pieces.forEach((piece, p) => {
    for (let i = 0; i < piece.length; i++) {
      if (/\s/.test(piece[i]!)) continue;
      packed += piece[i];
      places.push([p, i]);
    }
  });
  const at = packed.indexOf(wanted);
  if (at < 0) return null;
  const [piece, last] = places[at + wanted.length - 1]!;
  return { from: places[at]!, to: [piece, last + 1] };
}

/** What the discussions need of a comment. */
export interface Said {
  id: string;
  parent_id?: string | null;
  resolved_at?: string | null;
}

/** The comments by discussion, in their order, with the answers of each: the open ones, then the settled ones. */
export function discussions<C extends Said>(all: readonly C[]): { open: [C, C[]][]; settled: [C, C[]][] } {
  const answers = new Map<string, C[]>();
  for (const c of all) {
    if (c.parent_id) answers.set(c.parent_id, [...(answers.get(c.parent_id) ?? []), c]);
  }
  const first = all.filter((c) => !c.parent_id).map((c): [C, C[]] => [c, answers.get(c.id) ?? []]);
  return { open: first.filter(([c]) => !c.resolved_at), settled: first.filter(([c]) => c.resolved_at) };
}
