// cspell:ignore Demandé demande Toits Couverture Jardins Blanchet
// The tables of the demo (ADR-0182). Their rows are found, sorted and added up by the server, whatever is
// asked, so no recording holds the answers: this does the same with two tables of the fictional account,
// written here in English and shown in the language of the page (packages/i18n/messages/demo, `tables`).

import { compile } from "@bragnan/client/formula";
import { isItem, type Item } from "./contract";
import type { State } from "./state";

/** What the demo cannot do: the page says so. */
export const NOT_HERE = Symbol("not here");

type Cells = Record<string, unknown>;
interface Row extends Item {
  id: string;
  cells: Cells;
  position: number;
}
interface Kept {
  table: Item;
  fields: Item[];
  views: Item[];
  rows: Row[];
  events: Map<string, Item[]>;
}

const DAY_MS = 86_400_000;
const PATH = /^\/api\/v1\/tables(?:\/([^/]+))?(?:\/([^/]+))?(?:\/([^/]+))?$/;

const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const items = (v: unknown): Item[] => list(v).filter(isItem);
const text = (v: unknown): string => (typeof v === "string" ? v : typeof v === "number" ? String(v) : "");
const empty = (v: unknown) =>
  v === undefined || v === null || v === "" || v === false || (Array.isArray(v) && v.length === 0);
const plain = (v: string) => v.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

type Column = [key: string, name: string, kind: string, options?: Item, rules?: Item];

export class DemoTables {
  private readonly kept: Kept[] = [];
  /** What is on the home screen: a table, or one of its views. */
  private readonly pinned: { table: string; view: string | null }[] = [];

  constructor(private readonly state: State) {
    // A recording made before the tables says nothing of them.
    const features = state.object("/api/v1/me")?.features;
    if (Array.isArray(features) && !features.includes("tables")) features.push("tables");
  }

  /** The two tables of the account that has a past. Gives the first one. */
  fill(): string {
    const day = (from: number) =>
      new Date(Date.parse(this.state.now()) + from * DAY_MS).toISOString().slice(0, 10);
    const quotes = this.make(
      {
        name: "Quotes for the house",
        description: "Who offered what, and what I decided.",
        icon: "building",
      },
      [
        ["company", "Company", "text", {}, { required: true }],
        [
          "state",
          "Where it is",
          "choice",
          {
            choices: [
              { id: "asked", name: "Asked", color: "grey" },
              { id: "received", name: "Received", color: "blue" },
              { id: "accepted", name: "Accepted", color: "green" },
              { id: "declined", name: "Declined", color: "red" },
            ],
          },
        ],
        [
          "work",
          "Work",
          "tags",
          {
            choices: [
              { id: "roof", name: "Roof", color: "violet" },
              { id: "gutters", name: "Gutters", color: "amber" },
              { id: "terrace", name: "Terrace", color: "green" },
            ],
          },
        ],
        ["price", "Price", "money", { currency: "EUR" }],
        ["deposit", "Deposit at 30 %", "formula", { formula: "price * 0.3", decimals: 0, unit: "€" }],
        ["visit", "Visit", "date"],
        ["insured", "Insured", "checkbox"],
        ["email", "Email", "email", {}, { unique: true }],
      ],
    );
    const works: [string, string, string[], number | null, number | null, boolean][] = [
      ["Toits du Sud", "received", ["roof"], 7850, -6, true],
      ["Atelier Moreau", "accepted", ["roof", "gutters"], 9400, -11, true],
      ["Couverture Lenoir", "asked", ["roof", "gutters"], null, 3, false],
      ["Pierre & Pin", "received", ["terrace"], 4200, -2, true],
      ["Jardins Blanchet", "declined", ["terrace"], 6100, -15, true],
      ["Zinc et Compagnie", "asked", ["gutters"], null, 5, false],
    ];
    for (const [company, state, work, price, visit, insured] of works) {
      const name = plain(company).replace(/[^a-z]+/g, "-");
      this.add(quotes, {
        company,
        state,
        work,
        price,
        visit: visit === null ? null : day(visit),
        insured,
        email: `contact@${name}.example`,
      });
    }
    quotes.views.push(
      this.view("Waiting for an answer", {
        filter: { conditions: [{ field: "state", op: "is", value: "asked" }], any: false },
        sort: [{ field: "visit", descending: false }],
        hidden: ["deposit"],
      }),
      { ...this.view("By status", { group_by: "state", hidden: ["deposit"] }), kind: "columns" },
    );

    const books = this.make(
      { name: "Books to read", description: null, icon: "book", color: "green", created_by_agent: true },
      [
        ["title", "Title", "text", {}, { required: true }],
        ["pages", "Pages", "number"],
        ["read", "Read", "checkbox"],
        ["before", "To read before", "date"],
      ],
    );
    for (const [title, pages, read, before] of [
      ["A short novel by the sea", 164, true, null],
      ["An essay on walking", 212, false, 9],
      ["The letters Nora suggested", 340, false, 24],
    ] as const)
      this.add(books, { title, pages, read, before: before === null ? null : day(before) });
    return text(quotes.table.id);
  }

  private make(table: Item, columns: Column[]): Kept {
    const kept: Kept = {
      table: this.state.make("DataTable", {
        color: "violet",
        position: this.kept.length,
        can_edit: true,
        ...table,
      }),
      fields: [],
      views: [],
      rows: [],
      events: new Map(),
    };
    columns.forEach(([key, name, kind, options, rules], i) =>
      kept.fields.push(this.field(kept, { key, name, kind, options: options ?? {}, position: i, ...rules })),
    );
    this.kept.push(kept);
    return kept;
  }

  private field(k: Kept, fields: Item): Item {
    return this.state.make("TableField", {
      table_id: k.table.id,
      required: false,
      unique: false,
      position: k.fields.length,
      ...fields,
    });
  }

  private view(name: string, config: Item, kind = "grid"): Item {
    return this.state.make("TableView", {
      name,
      kind,
      config: { filter: { conditions: [], any: false }, sort: [], hidden: [], ...config },
      position: 0,
    });
  }

  private add(k: Kept, cells: Cells): Row {
    const row = this.state.make("TableRow", { position: k.rows.length, created_by_agent: false }) as Row;
    row.cells = {};
    k.rows.push(row);
    this.write(k, row, cells, "created");
    return row;
  }

  /** Cells by the key or the name of their column, then what is computed from them. */
  private write(k: Kept, row: Row, cells: Cells, kind: "created" | "changed") {
    const data: Item = {};
    for (const [name, value] of Object.entries(cells)) {
      const field = this.column(k, name);
      if (!field || field.kind === "formula") continue;
      const key = text(field.key);
      const before = row.cells[key] ?? null;
      const chosen = this.chosen(field, value);
      if (empty(chosen)) delete row.cells[key];
      else row.cells[key] = chosen;
      const after = row.cells[key] ?? null;
      if (JSON.stringify(before) !== JSON.stringify(after)) data[key] = [before, after];
    }
    this.compute(k, row);
    row.updated_at = this.state.now();
    k.table.rows = k.rows.length;
    k.table.updated_at = this.state.now();
    if (Object.keys(data).length === 0 && kind === "changed") return;
    const me = this.state.object("/api/v1/me")?.user;
    const event = this.state.make("TableRowEvent", {
      actor_user_id: isItem(me) ? me.id : null,
      actor_name: isItem(me) ? me.display_name : null,
      by_agent: false,
      kind,
      data: kind === "created" ? {} : data,
    });
    k.events.set(row.id, [event, ...(k.events.get(row.id) ?? [])]);
  }

  /** A choice is kept by its id, whatever it was said by. */
  private chosen(field: Item, value: unknown): unknown {
    const choices = items(isItem(field.options) ? field.options.choices : []);
    if (choices.length === 0) return value;
    const id = (said: unknown) =>
      choices.find((c) => c.id === said || plain(text(c.name)) === plain(text(said)))?.id;
    return Array.isArray(value) ? value.map(id).filter(Boolean) : id(value);
  }

  private compute(k: Kept, row: Row) {
    for (const f of k.fields) {
      if (f.kind !== "formula") continue;
      const key = text(f.key);
      delete row.cells[key];
      const numbers: Record<string, number> = {};
      for (const [name, v] of Object.entries(row.cells)) if (typeof v === "number") numbers[name] = v;
      try {
        const value = compile(text(isItem(f.options) ? f.options.formula : ""))(numbers);
        if (Number.isFinite(value)) row.cells[key] = value;
      } catch {
        // A column it needs is empty in this row: so is this one.
      }
    }
  }

  private column(k: Kept, name: string): Item | undefined {
    return (
      k.fields.find((f) => f.key === name) ??
      k.fields.find(
        (f) => plain(text(f.name)) === plain(name) || plain(this.state.shown(text(f.name))) === plain(name),
      )
    );
  }

  /** What a cell says, in the language of the page. */
  private said(field: Item, value: unknown): string {
    const choices = items(isItem(field.options) ? field.options.choices : []);
    return (Array.isArray(value) ? value : [value])
      .map((v) => this.state.shown(text(choices.find((c) => c.id === v)?.name ?? v)))
      .join(" ");
  }

  private holds(k: Kept, row: Row, c: Item): boolean {
    const field = this.column(k, text(c.field));
    if (!field) return true;
    const cell = row.cells[text(field.key)];
    const day = (v: string) => {
      const by = /^today([+-]\d+)?$/.exec(v);
      if (!by) return v;
      return new Date(Date.parse(this.state.now()) + Number(by[1] ?? 0) * DAY_MS).toISOString().slice(0, 10);
    };
    const wanted = (Array.isArray(c.value) ? c.value : [c.value]).map((v: unknown) =>
      typeof v === "string" ? day(v) : v,
    );
    const same = () =>
      field.kind === "checkbox"
        ? wanted.some((v) => (v === true || v === "true") === (cell === true))
        : wanted.some((v) =>
            (Array.isArray(cell) ? cell : [cell]).some((x) => plain(text(x)) === plain(text(v)) && !empty(x)),
          );
    const has = () => wanted.some((v) => plain(this.said(field, cell)).includes(plain(text(v))));
    const against = () => {
      if (empty(cell)) return null;
      const [a, b] = [cell, wanted[0]];
      if (typeof a === "number") return a - Number(b);
      return text(a) < text(b) ? -1 : text(a) > text(b) ? 1 : 0;
    };
    const by = (test: (n: number) => boolean) => {
      const n = against();
      return n !== null && !Number.isNaN(n) && test(n);
    };
    switch (c.op) {
      case "is":
        return same();
      case "is_not":
        return !same();
      case "contains":
        return has();
      case "does_not_contain":
        return !has();
      case "less":
        return by((n) => n < 0);
      case "at_most":
        return by((n) => n <= 0);
      case "more":
        return by((n) => n > 0);
      case "at_least":
        return by((n) => n >= 0);
      case "empty":
        return empty(cell);
      case "not_empty":
        return !empty(cell);
      default:
        return true;
    }
  }

  private found(k: Kept, asked: Item): Row[] {
    const conditions = items(asked.conditions);
    // What a widget of a page asks besides: all of these.
    const also = items(asked.also);
    const words = plain(text(asked.search)).split(/\s+/).filter(Boolean);
    return k.rows.filter((row) => {
      if (words.length > 0) {
        const all = plain(k.fields.map((f) => this.said(f, row.cells[text(f.key)])).join(" "));
        if (!words.every((w) => all.includes(w))) return false;
      }
      const holds = (c: Item) => this.holds(k, row, c);
      if (!also.every(holds)) return false;
      if (conditions.length === 0) return true;
      return asked.any === true ? conditions.some(holds) : conditions.every(holds);
    });
  }

  private sorted(k: Kept, rows: Row[], sort: Item[]): Row[] {
    const order = sort.flatMap((s) => {
      const field = this.column(k, text(s.field));
      return field ? [{ field, down: s.descending === true }] : [];
    });
    return [...rows].sort((a, b) => {
      for (const { field, down } of order) {
        const [x, y] = [a.cells[text(field.key)], b.cells[text(field.key)]];
        // What is empty is last, whatever the direction.
        if (empty(x) !== empty(y)) return empty(x) ? 1 : -1;
        const by =
          typeof x === "number" && typeof y === "number"
            ? x - y
            : this.said(field, x).localeCompare(this.said(field, y));
        if (by !== 0) return down ? -by : by;
      }
      return a.position - b.position;
    });
  }

  private summary(k: Kept, asked: Item): Item {
    const rows = this.found(k, asked);
    const measures = items(asked.measures);
    const group = (value: string | null, of: Row[]): Item => ({
      value,
      count: of.length,
      measures: measures.map((m) => {
        const numbers = of
          .map((r) => r.cells[text(this.column(k, text(m.field))?.key)])
          .filter((n): n is number => typeof n === "number");
        if (numbers.length === 0) return null;
        if (m.measure === "least") return Math.min(...numbers);
        if (m.measure === "most") return Math.max(...numbers);
        const sum = numbers.reduce((a, b) => a + b, 0);
        return m.measure === "average" ? sum / numbers.length : sum;
      }),
    });
    /** The Monday of the week of a day. */
    const monday = (v: string) => {
      const day = new Date(`${v.slice(0, 10)}T00:00:00Z`);
      return new Date(day.getTime() - ((day.getUTCDay() + 6) % 7) * DAY_MS).toISOString().slice(0, 10);
    };
    const start = (v: string) =>
      asked.period === "week"
        ? monday(v)
        : asked.period === "day"
          ? v.slice(0, 10)
          : `${v.slice(0, asked.period === "year" ? 4 : 7)}${asked.period === "year" ? "-01" : ""}-01`;
    /** The rows, by what they have in this column. */
    const grouped = (by: Item, of: Row[]) => {
      const groups = new Map<string | null, Row[]>();
      const dated = by.kind === "date" || by.kind === "date_time";
      for (const c of items(isItem(by.options) ? by.options.choices : [])) groups.set(text(c.id), []);
      for (const row of of) {
        const cell = row.cells[text(by.key)];
        const values = empty(cell) ? [null] : (Array.isArray(cell) ? cell : [cell]).map((v) => text(v));
        for (const v of values) {
          const value = v !== null && dated ? start(v) : v;
          groups.set(value, [...(groups.get(value) ?? []), row]);
        }
      }
      return [...groups].filter(([, some]) => some.length > 0);
    };
    const by = this.column(k, text(asked.group_by));
    const split = this.column(k, text(asked.split_by));
    const groups = by ? grouped(by, rows) : [];
    const two = (Array.isArray(asked.points) ? asked.points : []).map((c) =>
      text(this.column(k, text(c))?.key),
    );
    return {
      total: group(null, rows),
      groups: groups.map(([value, of]) => group(value, of)),
      parts: split
        ? groups.flatMap(([value, of]) =>
            grouped(split, of).map(([other, some]) => ({ ...group(value, some), split: other })),
          )
        : [],
      points:
        two.length === 2
          ? rows.map((r) => two.map((c) => r.cells[c])).filter((p) => p.every((n) => typeof n === "number"))
          : [],
      labels: {},
    };
  }

  private detail(k: Kept): Item {
    return { ...k.table, fields: k.fields, views: k.views };
  }

  /** Answers a request about tables; `undefined` when there is no such thing. */
  answer(method: string, url: URL, input: Item): unknown {
    const [, first, second, third] = PATH.exec(url.pathname) ?? [];
    if (first === "search") {
      const asked = url.searchParams.get("q") ?? "";
      return this.kept.flatMap((k) =>
        this.found(k, { search: asked }).map((r) => ({
          table_id: k.table.id,
          table_name: k.table.name,
          row_id: r.id,
          title: text(r.cells[text(k.fields[0]?.key)]),
        })),
      );
    }
    // A file is read by the server, and nothing was ever imported here.
    if (first === "imports") return method === "GET" && !second ? [] : NOT_HERE;
    if (first === "pins") return this.pins();
    if (!first) {
      if (method === "POST") return this.create(input);
      const put = url.searchParams.get("archived") === "true";
      return this.kept.filter((k) => (typeof k.table.archived_at === "string") === put).map((k) => k.table);
    }
    const at = this.kept.findIndex((k) => k.table.id === first);
    const k = this.kept[at];
    if (!k) return undefined;
    if (!second) {
      if (method === "GET") return this.detail(k);
      if (method === "DELETE") {
        this.kept.splice(at, 1);
        return null;
      }
      const { archived, fields: _, ...rest } = input;
      Object.assign(k.table, given(rest));
      if (typeof archived === "boolean") k.table.archived_at = archived ? this.state.now() : null;
      return this.detail(k);
    }
    if (second === "summary") return this.summary(k, input);
    if (second === "export") return NOT_HERE;
    if (second === "pin") return this.pin(first, input);
    if (second === "rows") return this.rows(k, method, third, input);
    if (second === "fields") return this.columns(k, method, third, input);
    if (second === "views") {
      if (!third) {
        const view = this.view(
          text(input.name),
          isItem(input.config) ? input.config : {},
          text(input.kind) || "grid",
        );
        k.views.push(view);
        return view;
      }
      const i = k.views.findIndex((v) => v.id === third);
      if (i < 0) return undefined;
      if (method === "DELETE") {
        k.views.splice(i, 1);
        return null;
      }
      return Object.assign(k.views[i]!, given(input));
    }
    return undefined;
  }

  private pin(table: string, input: Item): null {
    const view = text(input.view_id) || null;
    const i = this.pinned.findIndex((p) => p.table === table && p.view === view);
    if (i >= 0) this.pinned.splice(i, 1);
    if (input.pinned === true) this.pinned.push({ table, view });
    return null;
  }

  private pins(): Item[] {
    return this.pinned.flatMap((p) => {
      const k = this.kept.find((x) => x.table.id === p.table);
      const view = k?.views.find((v) => v.id === p.view);
      // What was deleted since is no longer there.
      if (!k || (p.view && !view)) return [];
      const config = isItem(view?.config) ? view.config : {};
      const count = this.found(k, isItem(config.filter) ? config.filter : {}).length;
      const { name, icon, color } = k.table;
      return [
        {
          table_id: p.table,
          view_id: p.view,
          name: view?.name ?? name,
          table_name: name,
          icon,
          color,
          count,
        },
      ];
    });
  }

  private create(input: Item): Item {
    const { fields, ...rest } = input;
    const k = this.make(given(rest), []);
    for (const f of items(fields)) this.addField(k, f);
    return this.detail(k);
  }

  private addField(k: Kept, input: Item): Item {
    const base =
      plain(text(input.name))
        .replace(/[^a-z0-9]+/g, "_")
        .replace(/^_|_$/g, "") || "column";
    let key = base;
    for (let n = 2; k.fields.some((f) => f.key === key); n++) key = `${base}_${n}`;
    const field = this.field(k, { options: {}, ...given(input), key });
    this.named(field);
    k.fields.push(field);
    for (const r of k.rows) this.compute(k, r);
    return field;
  }

  /** The server gives its id to a choice that has none. */
  private named(field: Item) {
    if (!isItem(field.options)) return;
    for (const c of items(field.options.choices)) if (!text(c.id)) c.id = this.state.uuid();
  }

  private columns(k: Kept, method: string, id: string | undefined, input: Item): unknown {
    if (!id) return this.addField(k, input);
    const field = k.fields.find((f) => f.id === id);
    if (!field) return undefined;
    if (method === "DELETE") {
      k.fields.splice(k.fields.indexOf(field), 1);
      for (const r of k.rows) delete r.cells[text(field.key)];
      return null;
    }
    const { accept_loss: _, ...rest } = given(input);
    Object.assign(field, rest);
    this.named(field);
    k.fields.sort((a, b) => Number(a.position) - Number(b.position));
    for (const r of k.rows) this.compute(k, r);
    return { field, emptied: 0 };
  }

  private rows(k: Kept, method: string, id: string | undefined, input: Item): unknown {
    if (id === "find") {
      const all = this.sorted(k, this.found(k, input), items(input.sort));
      const from = Number(input.offset ?? 0);
      return { rows: all.slice(from, from + Number(input.limit ?? 100)), total: all.length, labels: {} };
    }
    if (id === "delete") {
      const gone = list(input.rows);
      const left = k.rows.filter((r) => !gone.includes(r.id));
      const deleted = k.rows.length - left.length;
      k.rows.splice(0, k.rows.length, ...left);
      k.table.rows = left.length;
      return { deleted };
    }
    if (id) {
      const row = k.rows.find((r) => r.id === id);
      return row && method === "GET"
        ? { row, labels: {}, named_by: [], events: k.events.get(id) ?? [] }
        : undefined;
    }
    const saved = { created: [] as string[], updated: [] as string[], unchanged: [] as string[] };
    for (const asked of items(input.rows)) {
      const cells = isItem(asked.cells) ? asked.cells : {};
      const row = k.rows.find((r) => r.id === asked.id);
      if (row) {
        if (typeof asked.position === "number") row.position = asked.position;
        this.write(k, row, cells, "changed");
        saved.updated.push(row.id);
      } else saved.created.push(this.add(k, cells).id);
    }
    return saved;
  }
}

/** Without what was sent as `null` for "not given". */
function given(input: Item): Item {
  return Object.fromEntries(Object.entries(input).filter(([, v]) => v !== null && v !== undefined));
}
