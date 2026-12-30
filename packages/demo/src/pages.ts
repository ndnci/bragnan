// The pages of the demo (ADR-0260): what a visitor arranges is kept while the page is open, by the rules of the server
// (crates/pages). Their words are written here in English and shown in the language of the page (packages/i18n/messages/demo).

import contract from "../../../contracts/page-tiles.json";
import { COLUMNS, samePlaces, type Place } from "@bragnan/client/grid";
import { LISBON } from "./around";
import { isItem, type Item } from "./contract";
import { LEAVES_IN } from "./life";
import type { State } from "./state";

const PATH = /^\/api\/v1\/pages(?:\/([^/]+))?(?:\/(tiles|places))?(?:\/([^/]+))?$/;
/** Characters of a note or an answer in the list. */
const FIRST_WORDS = 280;

type Tile = Item & Place & { kind: string; config: Item };
type Page = Item & { id: string; tiles: Tile[] };
/** What is wrong with a request, by field. */
export class Refused {
  constructor(
    readonly field: string,
    readonly code: string,
  ) {}
}

const text = (v: unknown): string => (typeof v === "string" ? v.trim() : "");
const cover = (a: Omit<Place, "id">, b: Omit<Place, "id">) =>
  a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

export class DemoPages {
  private readonly pages: Page[] = [];

  constructor(private readonly state: State) {
    // A recording made before them says nothing of these.
    const { features, preferences } = this.person();
    if (preferences) preferences.first_page ??= "";
    if (Array.isArray(features))
      for (const one of ["pages", "weather"]) if (!features.includes(one)) features.push(one);
  }

  private person(): { features?: unknown; preferences?: Item } {
    const me = this.state.object("/api/v1/me");
    const user = isItem(me?.user) ? me.user : undefined;
    return { features: me?.features, preferences: isItem(user?.preferences) ? user.preferences : undefined };
  }

  /** The pages of the account that has a past; one shows a table. */
  fill(table: string | undefined) {
    this.make({ name: "My day", icon: "coffee", colour: "violet", start: "day" });
    const house = this.make({ name: "House repairs", icon: "home", colour: "amber" });
    if (table) this.add(house, { kind: "table", config: { table_id: table } });
    this.add(house, {
      kind: "note",
      title: "To ask",
      config: { text: "Do the gutters come with the roof? And who takes the old tiles away?" },
    });
    this.add(house, { kind: "clock" });
    this.place(house, [
      [0, 0, 8, 6],
      [8, 0, 4, 3],
      [8, 3, 4, 3],
    ]);
    const trip = this.make({ name: "Lisbon", icon: "plane", colour: "teal" });
    this.add(trip, { kind: "weather", config: { ...LISBON } });
    const leaves = new Date(Date.parse(this.state.now()) + LEAVES_IN * 86_400_000);
    this.add(trip, { kind: "countdown", config: { day: leaves.toISOString().slice(0, 10) } });
    this.add(trip, { kind: "files" });
    this.add(trip, { kind: "month" });
    this.place(trip, [
      [0, 0, 5, 5],
      [5, 0, 3, 5],
      [0, 5, 8, 5],
      [8, 0, 4, 7],
    ]);
    const glance = this.make({ name: "At a glance", icon: "heart", colour: "pink" });
    for (const kind of [
      "mail",
      "health",
      "bank",
      "goals",
      "spending",
      "reminders",
      "birthdays",
      "automations",
    ])
      this.add(glance, { kind });
    this.add(glance, {
      kind: "links",
      config: {
        links: [
          { name: "Old Town Library", url: "https://library.example" },
          { name: "Riverside Nursery", url: "https://nursery.example" },
          { name: "Trains to Lisbon", url: "https://trains.example" },
        ],
      },
    });
    this.place(glance, [
      [0, 0, 4, 6],
      [4, 0, 4, 5],
      [8, 0, 4, 4],
      [0, 6, 4, 5],
      [4, 5, 4, 3],
      [8, 4, 4, 5],
      [4, 8, 4, 3],
      [0, 11, 8, 4],
      [8, 9, 4, 3],
    ]);
  }

  private place(page: Page, at: [number, number, number, number][]) {
    page.tiles.forEach((tile, i) => {
      const [x, y, w, h] = at[i] ?? [tile.x, tile.y, tile.w, tile.h];
      Object.assign(tile, { x, y, w, h });
    });
  }

  private make(input: Item): Page {
    const page = this.state.make("PersonPage", {
      name: text(input.name),
      icon: text(input.icon) || null,
      colour: text(input.colour) || null,
      tiles: [],
    }) as Page;
    const start = contract.starts.find((s) => s.id === text(input.start));
    for (const { kind } of start?.tiles ?? []) this.add(page, { kind });
    this.place(page, (start?.tiles.map((t) => t.at) ?? []) as [number, number, number, number][]);
    this.pages.push(page);
    return page;
  }

  private add(page: Page, input: Item): Page | Refused {
    const kind = contract.tiles.find((k) => k.id === input.kind);
    if (!kind) return new Refused("kind", "invalid");
    if (page.tiles.length >= contract.most.tiles) return new Refused("kind", "too_many");
    if (kind.once && page.tiles.some((t) => t.kind === kind.id)) return new Refused("kind", "exists");
    const { w, h } = kind;
    const end = Math.max(0, ...page.tiles.map((t) => t.y + t.h));
    let [x, y] = [0, 0];
    // The first place where it fits, from the top.
    while (y < end && page.tiles.some((t) => cover(t, { x, y, w, h })))
      if (++x > COLUMNS - w) [x, y] = [0, y + 1];
    if (y >= end) [x, y] = [0, end];
    page.tiles.push(
      this.state.make("PageTile", {
        kind: kind.id,
        title: text(input.title) || null,
        colour: text(input.colour) || null,
        config: isItem(input.config) ? input.config : {},
        x,
        y,
        w,
        h,
      }) as Tile,
    );
    return this.changed(page);
  }

  private changed(page: Page): Page {
    page.updated_at = this.state.now();
    page.tiles.sort((a, b) => a.y - b.y || a.x - b.x);
    return page;
  }

  /** Answers a request about pages; `undefined` when there is no such thing. */
  answer(method: string, url: URL, input: Item): unknown {
    const [, id, part, tileId] = PATH.exec(url.pathname) ?? [];
    if (!id) {
      if (method === "POST") return text(input.name) ? this.make(input) : new Refused("name", "required");
      return this.pages.map((page) => ({ ...page, tiles: page.tiles.map(short) }));
    }
    const at = this.pages.findIndex((p) => p.id === id);
    const page = this.pages[at];
    if (!page) return undefined;
    if (part === "places") {
      const places = (Array.isArray(input.places) ? input.places : []) as Place[];
      if (samePlaces(page.tiles, places)) return page;
      const to = new Map(places.map((p) => [p.id, p]));
      if (page.tiles.some((t) => !to.has(t.id))) return new Refused("places", "changed");
      for (const tile of page.tiles) {
        const { x, y, w, h } = to.get(tile.id)!;
        Object.assign(tile, { x, y, w, h });
      }
      return this.changed(page);
    }
    if (part === "tiles") {
      if (!tileId) return this.add(page, input);
      const i = page.tiles.findIndex((t) => t.id === tileId);
      const tile = page.tiles[i];
      if (!tile) return undefined;
      if (method === "DELETE") page.tiles.splice(i, 1);
      else looks(tile, input, ["title", "colour"]);
      if (isItem(input.config)) tile.config = input.config;
      return this.changed(page);
    }
    if (method === "DELETE") {
      this.pages.splice(at, 1);
      // It opened first: the home screen is back.
      const { preferences } = this.person();
      if (preferences?.first_page === page.id) preferences.first_page = "";
      return null;
    }
    if (method === "GET") return page;
    if (text(input.name)) page.name = text(input.name);
    looks(page, input, ["icon", "colour"]);
    return this.changed(page);
  }
}

/** What is given replaces what was; an empty text takes it off. */
function looks(of: Item, input: Item, names: string[]) {
  for (const name of names) if (typeof input[name] === "string") of[name] = text(input[name]) || null;
}

function short(tile: Tile): Tile {
  const said = tile.config.text;
  return typeof said === "string"
    ? { ...tile, config: { ...tile.config, text: said.slice(0, FIRST_WORDS) } }
    : tile;
}
