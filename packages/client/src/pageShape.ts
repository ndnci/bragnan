// A page while it is read, for the web and the phone: where its widgets are, and the outline of what each kind shows. What is
// drawn while waiting has the shape of what takes its place, so that nothing moves when it comes.

import { COLUMNS, MAX_HEIGHT, type Place } from "./grid";

/**
 * The outlines: rows of a list, one large figure, the sky of the days, bars, a ring, boxes of a month, columns, lines of words,
 * a question and its field, one whole picture.
 */
export const WAITINGS = [
  "rows",
  "figure",
  "weather",
  "bars",
  "ring",
  "grid",
  "table",
  "text",
  "ask",
  "block",
] as const;
export type Waiting = (typeof WAITINGS)[number];

const SHAPES: Record<string, Waiting> = {
  clock: "figure",
  countdown: "figure",
  timer: "figure",
  weather: "weather",
  chart: "bars",
  spending: "bars",
  health: "bars",
  month: "grid",
  album: "grid",
  memories: "grid",
  turns: "text",
  brief: "text",
  written: "text",
  table: "table",
  form: "ask",
  answer: "text",
  note: "text",
  ask: "ask",
  map: "block",
  app: "block",
  folder: "block",
  file: "block",
  image: "block",
  media: "block",
  site: "block",
  html: "block",
  terminal: "block",
  scene: "block",
  qr: "block",
};

/** The charts that are drawn round. */
const ROUND: readonly unknown[] = ["pie", "donut", "radar"];

/**
 * The outline of a widget; a list for those that show what the person has, and one picture for a kind not known here.
 * `round`: a chart that is drawn as a ring.
 */
export const shapeOf = (kind: string, round = false): Waiting =>
  kind === "chart" && round ? "ring" : (SHAPES[kind] ?? (kind ? "rows" : "block"));

/** Whether what a widget holds is drawn round: the one thing of its settings that changes its outline. */
export const isRound = (kind: string, config: unknown): boolean =>
  kind === "chart" &&
  typeof config === "object" &&
  config !== null &&
  ROUND.includes((config as { chart?: unknown }).chart);

/** A widget by its kind and its place alone: none of its words. */
export type PageShape = (Place & { kind: string; round?: true })[];

const whole = (n: unknown, least: number, most: number): n is number =>
  typeof n === "number" && Number.isInteger(n) && n >= least && n <= most;

/** The kinds and the places of these widgets. What was kept on a device is read with it too: anything else in it is left out. */
export function shapeOfPage(tiles: readonly unknown[]): PageShape {
  return tiles.flatMap((tile, i) => {
    if (typeof tile !== "object" || tile === null) return [];
    const { id, kind, x, y, w, h, round, config } = tile as Record<string, unknown>;
    if (typeof kind !== "string" || kind.length > 40) return [];
    if (
      !whole(x, 0, COLUMNS - 1) ||
      !whole(w, 1, COLUMNS) ||
      !whole(y, 0, 10_000) ||
      !whole(h, 1, MAX_HEIGHT)
    )
      return [];
    const shape = { id: typeof id === "string" ? id : `${i}`, kind, x, y, w, h };
    return [round === true || isRound(kind, config) ? { ...shape, round: true as const } : shape];
  });
}
