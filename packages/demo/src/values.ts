// The data that the widgets of the demo's pages share (ADR-0285), by the rules of the server (crates/pages/src/values.rs).

import { fold } from "@bragnan/client/table";
import {
  countedAs,
  namesIn,
  recount,
  trailOf,
  VALUE_KINDS,
  type Sourced,
  type ValueShape,
} from "@bragnan/client/values";
import { isItem, type Item } from "./contract";
import { Refused, type Page } from "./pages";
import type { State } from "./state";

const PATH = /^\/api\/v1\/values(?:\/([^/]+?)(\/read)?)?$/;
const APIS = "/api/v1/apis";
const MINUTE = 60_000;

/** What the fictional API answers at every address: it is a little warmer each time it is read. */
const sensor = (times: number, at: string) => ({
  sensor: "garden",
  measured_at: at,
  now: { temperature: 21.5 + (times % 5) / 10, humidity: 48, wind: 6 },
  battery: { level: 86, charging: false },
});

const SENSORS: Item = {
  name: "Garden sensors",
  kind: "rest",
  base_url: "https://sensors.example",
  key_hosts: ["sensors.example"],
  auth: { as: "bearer" },
};

/** What its documentation says it can be asked. */
const DOCUMENTED = [
  { name: "now", path: "/v1/sensors/garden", summary: "What the garden sensor measures now" },
  { name: "hours", path: "/v1/sensors/garden/hours", summary: "Each hour of today" },
  { name: "one", path: "/v1/sensors/{sensor}", summary: "Another sensor, by its name" },
].map((o) => ({ kind: "rest", method: "GET", detail: "", ...o }));

/** What GitHub answered about Bragnan on 1 January 2027: the demo asks nobody. */
const GITHUB: Record<string, Item> = {
  "/repos/ndnci/bragnan": { stargazers_count: 21, open_issues_count: 4 },
  "/repos/ndnci/bragnan/releases/latest": { tag_name: "v0.35.0", published_at: "2027-01-01T10:17:43Z" },
};

/** What is at a place of an answer: `/now/temperature`. */
const inside = (answer: unknown, pointer: string): unknown =>
  trailOf(pointer).reduce<unknown>((at, key) => (isItem(at) ? at[key] : undefined), answer);
const TAKEN = new Set(["e", "pi", "if", "today"]);

type Value = Item &
  Sourced & {
    id: string;
    label: string;
    everywhere: boolean;
    pages: string[];
    source: Sourced["source"];
    /** When it was last read in its API, and why that failed. */
    asked?: { at: string | null; problem: string | null };
  };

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
  private times = 0;

  constructor(
    private readonly state: State,
    private readonly pages: () => readonly Page[],
    /** What a table comes to. */
    private readonly counted: (source: Item) => number | null,
  ) {}

  /** An API among those that are connected, once: that of the demo, or the one a page begins with. */
  connect(given: Item = SENSORS): string {
    const { name, allow_changes = false, ...asked } = given;
    const { body } = this.state.entries.get(`GET ${APIS}`) ?? {};
    const all = Array.isArray(body) ? body.filter(isItem) : [];
    const there = all.find((a) => isItem(a.setup) && a.setup.base_url === asked.base_url);
    if (there) return text(there.id);
    const setup = this.state.make("ApiSetup", { headers: {}, secret_headers: {}, ...asked });
    const documented = given === SENSORS ? DOCUMENTED : [];
    const api = this.state.make("ApiConnection", {
      name,
      slug: fold(text(name)).replace(/[^a-z0-9]+/g, "_"),
      enabled: true,
      allow_changes,
      key_missing: false,
      operations: documented.length,
      source: "written",
      status: "ok",
      setup,
      proposal: null,
      checked_at: this.state.now(),
    });
    this.state.put(APIS, [...all, api]);
    this.state.put(`${APIS}/${text(api.id)}/operations`, {
      operations: documented,
      total: documented.length,
    });
    return text(api.id);
  }

  /** Reads one in the API, as the server does when it is time. */
  read(value: Value): void {
    const at = this.state.now();
    const { path, pointer } = (value.source ?? {}) as Item;
    const found = inside(GITHUB[text(path)] ?? sensor(this.times++, at), text(pointer));
    const there = found !== undefined && !isItem(found);
    if (there)
      value.value =
        value.kind === "text" ? String(found) : value.kind === "date" ? String(found).slice(0, 10) : found;
    value.asked = { at: there ? at : (value.asked?.at ?? null), problem: there ? null : "nothing_there" };
  }

  private reading(v: Value): Item {
    const { at, problem } = v.asked ?? { at: null, problem: null };
    const every = Number((v.source as Item | null)?.every) || 60;
    const next = at ? new Date(Date.parse(at) + every * MINUTE).toISOString() : this.state.now();
    return { read_at: at, problem, next_at: problem ? null : next };
  }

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
    if (value.source) {
      if ("source" in input) {
        value.value = null;
        value.asked = undefined;
      }
    } else if ("value" in input) {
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
    const read = this.values.map(({ asked, ...v }) => ({
      ...v,
      ...(v.source?.from === "api" && { reading: this.reading({ ...v, asked }) }),
      ...(v.source?.from === "table" && { value: this.counted(v.source as Item) }),
      used_on: this.pages()
        .filter((p) => p.tiles.some((t) => usedBy(t).includes(v.name)))
        .map((p) => p.id),
    }));
    return recount(read, this.state.now().slice(0, 10)).map((v) =>
      v.source && v.source.from !== "api" && countedAs(v) === null
        ? { ...v, value: null, problem: "missing" }
        : v,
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
    const [, id, again] = PATH.exec(url.pathname) ?? [];
    if (id === "try") return { answer: sensor(this.times, this.state.now()), problem: null };
    if (!id) {
      if (method === "POST") return this.make(input);
      const page = url.searchParams.get("page");
      return this.shown().filter(
        (v) => !page || v.everywhere || v.pages.includes(page) || texts(v.used_on).includes(page),
      );
    }
    const value = this.values.find((v) => v.id === id);
    if (!value) return undefined;
    if (again) {
      if (value.source?.from !== "api") return new Refused("value", "invalid");
      this.read(value);
      return this.shown().find((v) => v.id === id);
    }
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
