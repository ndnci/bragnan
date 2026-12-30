// Where the tiles of a page go (ADR-0260): twelve columns, rows from the top, nothing covering anything and no hole above a
// tile. Every function gives new places and leaves those it was given as they are. The server refuses what overlaps.

import contract from "../../../contracts/page-tiles.json";

export const COLUMNS: number = contract.columns;
export const MAX_HEIGHT = 30;

export interface Place {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export type Way = "left" | "right" | "up" | "down";

const cover = (a: Place, b: Place) =>
  a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
const middle = (p: Place) => p.y + p.h / 2;
const between = (n: number, least: number, most: number) => Math.max(least, Math.min(most, Math.round(n)));
const byRow = (a: Place, b: Place) => a.y - b.y || a.x - b.x;

/** The order they are read in: that of a phone, where one is under the other. */
export const inOrder = <T extends Place>(tiles: readonly T[]): T[] => [...tiles].sort(byRow);

/** One after another: each goes up as far as it can, then down until it covers none of those before it. */
function settle<T extends Place>(tiles: readonly T[]): T[] {
  const there: T[] = [];
  for (const tile of tiles) {
    const free = (y: number) => !there.some((t) => cover(t, { ...tile, y }));
    let y = tile.y;
    while (y > 0 && free(y - 1)) y--;
    while (!free(y)) y++;
    there.push({ ...tile, y });
  }
  return there;
}

/**
 * One of them has a new place or a new size. Of those it now covers, `yields` says which go above it; the others go below.
 */
function around<T extends Place>(
  tiles: readonly T[],
  id: string,
  to: (tile: T) => T,
  yields: (other: T, held: T, before: T) => boolean,
): T[] {
  const tile = tiles.find((t) => t.id === id);
  if (!tile) return [...tiles];
  const held = to(tile);
  const others = inOrder(tiles.filter((t) => t.id !== id));
  const above = (t: T) => (cover(t, held) ? yields(t, held, tile) : byRow(t, held) < 0);
  return settle([...others.filter(above), held, ...others.filter((t) => !above(t))]);
}

/**
 * One is put down at this column and this row. Another it covers keeps its place when it was put past the middle of it: its
 * lower edge when it came down from above it, its upper edge otherwise, whatever their heights.
 */
export const moved = <T extends Place>(tiles: readonly T[], id: string, x: number, y: number): T[] =>
  around(
    tiles,
    id,
    (t) => ({ ...t, x: between(x, 0, COLUMNS - t.w), y: Math.max(0, Math.round(y)) }),
    (other, held, before) => {
      const fell = before.y < other.y && before.x < other.x + other.w && other.x < before.x + before.w;
      return fell ? held.y + held.h > middle(other) : held.y >= middle(other);
    },
  );

/** One takes this many columns and rows, never fewer than `least`; it stays where it is, and pushes the others. */
export const resized = <T extends Place>(
  tiles: readonly T[],
  id: string,
  w: number,
  h: number,
  least: readonly [number, number] = [1, 1],
): T[] =>
  around(
    tiles,
    id,
    (t) => ({ ...t, w: between(w, least[0], COLUMNS - t.x), h: between(h, least[1], MAX_HEIGHT) }),
    () => false,
  );

export const samePlaces = (a: readonly Place[], b: readonly Place[]): boolean =>
  a.length === b.length &&
  a.every((p) => b.some((q) => p.id === q.id && p.x === q.x && p.y === q.y && p.w === q.w && p.h === q.h));

/** One step with the keyboard: a column aside, or past what is above or below. The same places when there is no such step. */
export function stepped<T extends Place>(tiles: readonly T[], id: string, way: Way): T[] {
  const tile = tiles.find((t) => t.id === id);
  if (!tile) return [...tiles];
  if (way === "left" || way === "right") return moved(tiles, id, tile.x + (way === "left" ? -1 : 1), tile.y);
  for (let step = 1; step <= 2 * MAX_HEIGHT; step++) {
    const y = tile.y + (way === "up" ? -step : step);
    if (y < 0) break;
    const now = moved(tiles, id, tile.x, y);
    if (now.find((t) => t.id === id)!.y !== tile.y) return now;
  }
  return [...tiles];
}

/** From left to right, a new line when one is full: what is read first stays first. */
function flowing<T extends Place>(tiles: readonly T[]): T[] {
  let [x, y, line] = [0, 0, 0];
  return tiles.map((t) => {
    if (x + t.w > COLUMNS) [x, y, line] = [0, y + line, 0];
    const at = { ...t, x, y };
    x += t.w;
    line = Math.max(line, t.h);
    return at;
  });
}

/** On a phone: one changes places with the one read before it (-1) or after it (1). */
export function reordered<T extends Place>(tiles: readonly T[], id: string, by: -1 | 1): T[] {
  const order = inOrder(tiles);
  const at = order.findIndex((t) => t.id === id);
  const [one, other] = [order[at], order[at + by]];
  if (!one || !other) return [...tiles];
  const wanted = order.map((t) => (t === one ? other : t === other ? one : t));
  const swapped = settle(
    wanted.map((t) => {
      const from = t === one ? other : t === other ? one : t;
      return { ...t, x: Math.min(from.x, COLUMNS - t.w), y: from.y };
    }),
  );
  const kept = inOrder(swapped).every((t, i) => t.id === wanted[i]!.id);
  return kept ? swapped : flowing(wanted);
}
