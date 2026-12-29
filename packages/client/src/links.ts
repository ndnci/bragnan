/**
 * Which links of an answer are shown as cards, and which stay among the words (ADR-0235): the web app and the
 * phone draw the same ones. Nothing here asks for anything: a card is drawn from the answer alone, and what its
 * page says of itself comes after, from the server.
 */
import type { Block, Inline } from "./markdown";

/** A link and the words written with it: none of them is lost when it becomes a card. */
export interface LinkCard {
  url: string;
  /** Its words, when they are more than its address. */
  title?: string;
  /** What the answer says after it. */
  said: Inline[];
}

/** More links than this stay a list: a wall of cards is not read. */
export const MOST_CARDS = 24;
/** Past this, what is said of a link is a text, not the words of a card. */
const MOST_WORDS = 280;

export const isWebLink = (href: string) => /^https?:\/\/[^/\s]/i.test(href);

export const wordsOf = (content: readonly Inline[]): string =>
  content
    .map((c) =>
      "text" in c ? c.text : "content" in c ? wordsOf(c.content) : c.kind === "image" ? c.alt : " ",
    )
    .join("");

const bare = (text: string) => text.replace(/^https?:\/\/(www\.)?/i, "").replace(/\/$/, "");

/** The words of a link, unless they are its address. */
function titled(href: string, content: readonly Inline[]): { url: string; title?: string } {
  const title = wordsOf(content).trim();
  return { url: href, ...(title && bare(title) !== bare(href) && { title }) };
}

const blank = (c: Inline) => c.kind === "break" || (c.kind === "text" && !c.text.trim());

/** The link a line begins with, in bold or not; null when it begins with something else. */
function first(token: Inline | undefined): { url: string; title?: string } | null {
  if (!token) return null;
  if (token.kind === "link") return isWebLink(token.href) ? titled(token.href, token.content) : null;
  if (token.kind !== "strong" && token.kind !== "em") return null;
  const inside = token.content.filter((c) => !blank(c));
  return inside.length === 1 ? first(inside[0]) : null;
}

const holdsLink = (content: readonly Inline[]): boolean =>
  content.some((c) => c.kind === "link" || ("content" in c && holdsLink(c.content)));

/** What is between a link and what is said of it: a colon, a dash. */
const JOINT = /^\s*[:：\-–—·|,]*\s*/;

/** One line that is a link and what is said of it; null when it is something else. */
function card(content: readonly Inline[]): LinkCard | null {
  const start = content.findIndex((c) => !blank(c));
  const link = first(content[start]);
  if (!link) return null;
  const rest = content.slice(start + 1);
  while (rest[0]?.kind === "break") rest.shift();
  const [head] = rest;
  if (head?.kind === "text") {
    const text = head.text.replace(JOINT, "");
    // "[Rail](…)way": the link is a part of a word.
    if (text === head.text && /^[\p{L}\p{N}]/u.test(text)) return null;
    if (text) rest[0] = { kind: "text", text };
    else rest.shift();
  }
  // Two links on one line, or a long text: the list says more than cards would.
  if (holdsLink(rest) || rest.some((c) => c.kind === "image") || wordsOf(rest).length > MOST_WORDS)
    return null;
  return { ...link, said: rest.every(blank) ? [] : rest };
}

/** Lines of one paragraph. */
function lines(content: readonly Inline[]): Inline[][] {
  const all: Inline[][] = [[]];
  for (const c of content) {
    if (c.kind === "break") all.push([]);
    else all.at(-1)!.push(c);
  }
  return all.filter((l) => !l.every(blank));
}

/**
 * The cards a block is drawn as: a list whose items each begin with a link, a link alone on its line, or
 * several, one on each line. Null for everything else, that stays as it was written.
 */
export function linkCards(block: Block): LinkCard[] | null {
  let written: (Inline[] | null)[];
  if (block.kind === "list") {
    // The numbers of a list say something: an order, a rank.
    if (block.ordered || block.items.length < 2) return null;
    written = block.items.map(({ blocks, checked }) => {
      const [only] = blocks;
      return checked === undefined && blocks.length === 1 && only?.kind === "paragraph" ? only.content : null;
    });
  } else if (block.kind === "paragraph") {
    written = lines(block.content);
  } else return null;
  if (written.length === 0 || written.length > MOST_CARDS) return null;
  const cards = written.map((content) => content && card(content));
  if (!cards.every((c) => c !== null)) return null;
  // In a paragraph, a link followed by words is a sentence.
  if (block.kind === "paragraph" && cards.some((c) => c.said.length > 0)) return null;
  return cards;
}
