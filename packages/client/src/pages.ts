// What a page of the person can hold (ADR-0260), for the web and the phone: `contracts/page-tiles.json`.

import contract from "../../../contracts/page-tiles.json";
import { inOrder, type Place } from "./grid";
import { parseMarkdown } from "./markdown";
import { readView } from "./views";

export const TILE_KINDS = [
  "answer",
  "note",
  "table",
  "app",
  "agenda",
  "tasks",
  "inbox",
  "automations",
  "clock",
  "ask",
] as const;
export type TileKind = (typeof TILE_KINDS)[number];

interface TileRule {
  id: string;
  w: number;
  h: number;
  /** The fewest columns and rows. */
  least: readonly number[];
  /** One per page is enough. */
  once: boolean;
}

/** Pages of a person at most, and tiles on one. */
export const { pages: MOST_PAGES, tiles: MOST_TILES } = contract.most;

const RULES = new Map<string, TileRule>(contract.tiles.map((t) => [t.id, t]));

/** One of a later version of the server is not known here. */
export const isTileKind = (kind: string): kind is TileKind =>
  (TILE_KINDS as readonly string[]).includes(kind);

export function leastOf(kind: string): readonly [number, number] {
  const [w = 1, h = 1] = RULES.get(kind)?.least ?? [];
  return [w, h];
}

export const STARTS = ["blank", "day", "work"] as const;
export type Start = (typeof STARTS)[number];

/** The kinds a page can still take. An answer comes from under an answer, never from the list. */
export const addable = (there: readonly { kind: string }[]): TileKind[] =>
  TILE_KINDS.filter((k) => k !== "answer" && !(RULES.get(k)?.once && there.some((t) => t.kind === k)));

/** The symbol of a new page, until another one is chosen. */
export const startIcon = (start: Start): string | null =>
  contract.starts.find((s) => s.id === start)?.icon ?? null;

/** What a new page would hold, as tiles to draw. */
export const startTiles = (start: Start): (Place & { kind: string })[] =>
  (contract.starts.find((s) => s.id === start)?.tiles ?? []).map(({ kind, at }, i) => {
    const [x = 0, y = 0, w = 1, h = 1] = at;
    return { id: `${i}`, kind, x, y, w, h };
  });

/** What a tile holds, as the server gives it. */
export interface TileConfig {
  text?: string;
  run_id?: string;
  table_id?: string;
  view_id?: string;
  app?: string;
  zone?: string;
}
export const configOf = (config: unknown): TileConfig =>
  typeof config === "object" && config !== null ? (config as TileConfig) : {};

/** The first words of a text, without what draws it: for a small picture of the tile. */
export function firstWords(text: string, most = 90): string {
  const plain = text
    .replace(/(`{3,}|~{3,})[\s\S]*?(\1|$)/g, " ")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/^[\s>#*+-]+|[*_`|]/gm, " ")
    .replace(/\s+/g, " ")
    .trim();
  return plain.length > most ? `${plain.slice(0, most).trimEnd()}…` : plain;
}

/** One view of an answer, written as an answer of its own. */
export interface Piece {
  /** The title it was given. */
  title: string | null;
  text: string;
}

/** The views of an answer that can be pinned alone: none when they follow the controls of that answer. */
export function piecesOf(answer: string): Piece[] {
  const pieces: Piece[] = [];
  for (const block of parseMarkdown(answer, { whole: true })) {
    const read = block.kind === "code" ? readView(block) : null;
    if (block.kind !== "code" || (read?.state !== "ready" && read?.state !== "live")) continue;
    if (read.state === "ready" && read.view.name === "controls") return [];
    const data: unknown = read.state === "ready" ? read.view.data : read;
    const title = (data as { title?: unknown }).title;
    pieces.push({
      title: typeof title === "string" && title.trim() ? title.trim() : null,
      // A longer fence than any of the text.
      text: `~~~~~~${block.lang}\n${block.text}\n~~~~~~`,
    });
  }
  return pieces;
}

/** The pages whose name, or whose tiles, have these words. */
export function pagesWith<T extends { name: string; tiles: readonly { title?: string | null }[] }>(
  pages: readonly T[],
  words: string,
  fold: (text: string) => string = (t) => t.toLowerCase(),
): T[] {
  const wanted = fold(words).split(/\s+/).filter(Boolean);
  return pages.filter((p) => {
    const text = fold([p.name, ...p.tiles.map((t) => t.title ?? "")].join(" "));
    return wanted.every((w) => text.includes(w));
  });
}

export { inOrder };
