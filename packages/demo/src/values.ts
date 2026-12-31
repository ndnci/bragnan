// The data that the widgets of the demo's pages share (ADR-0285), by the rules of the server (crates/pages/src/values.rs).

import { fold } from "@bragnan/client/table";
import {
  countedAs,
  namesIn,
  recount,
  VALUE_KINDS,
  type Sourced,
  type ValueShape,
} from "@bragnan/client/values";
import { isItem, type Item } from "./contract";
import { Refused, type Page } from "./pages";
import type { State } from "./state";

const PATH = /^\/api\/v1\/values(?:\/([^/]+))?$/;
const TAKEN = new Set(["e", "pi", "if", "today"]);

type Value = Item &
  Sourced & { id: string; label: string; everywhere: boolean; pages: string[]; source: Sourced["source"] };

const text = (v: unknown): string => (typeof v === "string" ? v.trim() : "");
const texts = (v: unknown): string[] =>
  Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];

/** The names a widget uses: in its title and its texts, and those it lists. */
function usedBy(tile: { title?: unknown; config: Item }): string[] {
  const { config } = tile;
  const where = Array.isArray(config.where) ? config.where.filter(isItem) : [];
  return [
    ...namesIn(text(tile.title)),
    ...namesIn(text(config.text)),
    ...texts(config.values),
    ...texts(config.follows),
    ...where.map((w) => text(w.value)),
    text(config.place_value),
    text(config.day_value),
  ];
}

export class DemoValues {
  private values: Value[] = [];

  constructor(
    private readonly state: State,
    private readonly pages: () => readonly Page[],
    /** What a table comes to. */
    private readonly counted: (source: Item) => number | null,
  ) {}

  /** The name that texts and formulas use, from what people read. */
  private nameFor(label: string): string {
    const plain =
      fold(label)
        .replace(/[^a-z0-9]+/g, "_")
        .replace(/^[^a-z]+|_+$/g, "")
        .slice(0, 40) || "value";
    const taken = (name: string) => TAKEN.has(name) || this.values.some((v) => v.name === name);
    let name = plain;
    for (let n = 2; taken(name); n++) name = `${plain}_${n}`;
    return name;
  }

  make(input: Item): Item | Refused {
    const label = text(input.label);
    if (!label) return new Refused("label", "required");
    if (!(VALUE_KINDS as readonly string[]).includes(text(input.kind))) return new Refused("kind", "invalid");
    const value = this.state.make("PageValue", {
      name: this.nameFor(label),
      label,
      kind: input.kind,
      value: null,
      shape: {},
      source: null,
      everywhere: true,
      pages: [],
      used_on: [],
      access: "own",
    }) as Value;
    const wrong = this.write(value, input);
    if (wrong) return wrong;
    this.values.push(value);
    return this.shown().find((v) => v.id === value.id)!;
  }

  private write(value: Value, input: Item): Refused | null {
    if (text(input.label)) value.label = text(input.label);
    if (isItem(input.shape)) value.shape = input.shape as ValueShape;
    if ("source" in input) value.source = isItem(input.source) ? (input.source as Value["source"]) : null;
    if (value.source) value.value = null;
    else if ("value" in input) {
      const { min, max } = value.shape;
      const n = input.value;
      if (typeof n === "number" && ((min != null && n < min) || (max != null && n > max)))
        return new Refused("value", "out_of_range");
      value.value = n;
    }
    if (typeof input.everywhere === "boolean") value.everywhere = input.everywhere;
    if (Array.isArray(input.pages)) value.pages = texts(input.pages);
    if (value.everywhere) value.pages = [];
    value.updated_at = this.state.now();
    return null;
  }

  /** All of them, with what each is worth and where it is used. */
  shown(): Value[] {
    const read = this.values.map((v) => ({
      ...v,
      ...(v.source?.from === "table" && { value: this.counted(v.source as Item) }),
      used_on: this.pages()
        .filter((p) => p.tiles.some((t) => usedBy(t).includes(v.name)))
        .map((p) => p.id),
    }));
    return recount(read, this.state.now().slice(0, 10)).map((v) =>
      v.source && countedAs(v) === null ? { ...v, value: null, problem: "missing" } : v,
    );
  }

  /** What visitors of a page are given with it. */
  onTheWeb(page: Page): Item {
    const names = new Set(page.tiles.flatMap(usedBy));
    return Object.fromEntries(
      this.shown()
        .filter((v) => names.has(v.name))
        .map(({ name, label, kind, value, shape }) => [name, { label, kind, value: value ?? null, shape }]),
    );
  }

  /** Answers a request about them; `undefined` when there is no such thing. */
  answer(method: string, url: URL, input: Item): unknown {
    const id = PATH.exec(url.pathname)?.[1];
    if (!id) {
      if (method === "POST") return this.make(input);
      const page = url.searchParams.get("page");
      return this.shown().filter(
        (v) => !page || v.everywhere || v.pages.includes(page) || texts(v.used_on).includes(page),
      );
    }
    const value = this.values.find((v) => v.id === id);
    if (!value) return undefined;
    if (method === "DELETE") {
      const named = new RegExp(`\\b${value.name}\\b`);
      if (this.values.some((v) => v.source?.formula && named.test(v.source.formula)))
        return new Refused("value", "value_needed");
      this.values = this.values.filter((v) => v !== value);
      return null;
    }
    return this.write(value, input) ?? this.shown().find((v) => v.id === id);
  }
}
