// What a new page of the demo begins with, by the rules of the server (crates/pages/src/begin.rs): `@word` is a text in the
// language of the page, `~name` is the data, the table or the API made for this page, and `+3` is a day from today.

import contract from "../../../contracts/page-tiles.json";
import english from "../../../crates/pages/messages/en.json";
import { isItem, type Item } from "./contract";
import { Refused, type Page } from "./pages";
import type { State } from "./state";
import type { DemoValues } from "./values";

/** Of a text, by its start and its name (crates/pages/messages). */
export type StartTexts = Record<string, Record<string, string>>;

interface Start {
  id: string;
  values?: Item[];
  table?: Item & { fields: Item[]; rows: Item[] };
  api?: Item;
  tiles: { kind: string; at: number[]; title?: string; colour?: string; needs?: string; config?: Item }[];
}

type At = [number, number, number, number];

/** What a start is made with. */
export interface Hands {
  state: State;
  values: DemoValues;
  texts: () => StartTexts;
  /** Asks the tables of the demo, as the page does. */
  tables: (path: string, input: Item) => unknown;
  has: (part: string) => boolean;
  /** Puts a widget there: its column, its row, its width and its height. */
  add: (page: Page, tile: Item, at: At) => void;
}

const DAY_MS = 86_400_000;
/** Where a widget, or data, names a column. */
const COLUMNS_IN = ["group_by", "split_by", "day_field", "what_field", "note_field", "field"];
const text = (v: unknown) => (typeof v === "string" ? v : "");

/** Puts on a new page what it begins with, each thing where the contract has it. */
export function begin(page: Page, id: string, hands: Hands): void {
  const start = (contract.starts as Start[]).find((s) => s.id === id);
  if (!start) return;
  const { state, values } = hands;
  const made = new Map<string, string>();
  /** Of a column, by its name. */
  const keys = new Map<string, string>();

  const word = (name: string) => {
    const said = hands.texts()[id]?.[name] ?? (english as StartTexts)[id]?.[name] ?? "";
    return said.replace(/\{(\w+)\}/g, (hole, of: string) => (made.has(of) ? `{{${made.get(of)}}}` : hole));
  };
  const said = (given: string): string => {
    if (given.startsWith("@")) return word(given.slice(1));
    if (/^[+-]\d+$/.test(given))
      return new Date(Date.parse(state.now()) + Number(given) * DAY_MS).toISOString().slice(0, 10);
    return given.replace(/~([a-z_]+)/g, (whole, name: string) => made.get(name) ?? whole);
  };
  const whole = (given: unknown): unknown => {
    if (typeof given === "string") return said(given);
    if (Array.isArray(given)) return given.map(whole);
    if (!isItem(given)) return given;
    return Object.fromEntries(
      Object.entries(given).map(([k, v]) => {
        const now = whole(v);
        return [said(k), COLUMNS_IN.includes(k) ? (keys.get(text(now)) ?? now) : now];
      }),
    );
  };

  if (start.table) {
    const { rows, ...looks } = whole(start.table) as NonNullable<Start["table"]>;
    const table = hands.tables("", looks) as Item & { fields: Item[] };
    for (const f of table.fields) keys.set(text(f.name), text(f.key));
    hands.tables(`/${text(table.id)}/rows`, { rows: rows.map((cells) => ({ cells })) });
    made.set("table", text(table.id));
  }
  if (start.api) made.set("api", values.connect(start.api));
  for (const given of start.values ?? []) {
    const { id: name, shared, ...asked } = whole(given) as Item;
    const there =
      shared === true &&
      values.shown().find((v) => v.everywhere && v.label === asked.label && v.kind === asked.kind);
    const one =
      there ||
      values.make({ ...asked, everywhere: shared === true, pages: shared === true ? [] : [page.id] });
    if (!(one instanceof Refused)) made.set(text(name), text(one.name));
  }
  for (const { kind, title, colour, needs, config, at } of start.tiles)
    if (!needs || hands.has(needs))
      hands.add(page, { kind, title: title && said(title), colour, config: whole(config ?? {}) }, at as At);
}
