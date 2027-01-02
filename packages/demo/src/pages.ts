// The pages of the demo (ADR-0260): what a visitor arranges is kept while the page is open, by the rules of the server
// (crates/pages). Their words are written here in English and shown in the language of the page (packages/i18n/messages/demo).

import contract from "../../../contracts/page-tiles.json";
import { COLUMNS, samePlaces, type Place } from "@bragnan/client/grid";
import { ticked } from "@bragnan/client/habits";
import { lineOf, turnNow, type PagePeople, type PagePerson } from "@bragnan/client/turns";
import { LISBON, READ_SITES, SIGHTS } from "./around";
import { SHOWN } from "./home";
import { isItem, type Item } from "./contract";
import { LEAVES_IN } from "./life";
import type { State } from "./state";
import { begin, type StartTexts } from "./starts";
import { turnAfter } from "./turns";
import { DemoValues } from "./values";
import { namesData } from "./words";

const PATH =
  /^\/api\/v1\/pages(?:\/([^/]+))?(?:\/(tiles|places|shares|public|picture|versions|people))?(?:\/([^/]+?))?(\/items|\/restore|\/habits|\/turn-notices)?$/;
/** Characters of a note or an answer in the list. */
const FIRST_WORDS = 280;

/** Who a page can be shared with here (ADR-0270): the shared space of the demo and the others in it. */
export const NORA = {
  user_id: "018f0000-0000-7000-8000-00000000a001",
  workspace_id: null,
  name: "Nora Lind",
};
export const ELIAS = {
  user_id: "018f0000-0000-7000-8000-00000000a002",
  workspace_id: null,
  name: "Elias Berg",
};
export const HOUSE = {
  user_id: null,
  workspace_id: "018f0000-0000-7000-8000-00000000a003",
  name: "Our house",
};
/** The home that the page of the morning shows (`homes.ts`). */
export const OUR_HOME = "018f0000-0000-7000-8000-00000000b001";
/** How those two look, everywhere the demo shows them. */
export const FACES: Record<string, string> = { [NORA.user_id]: "f2", [ELIAS.user_id]: "m3" };
const OTHERS = [HOUSE, ELIAS, NORA];

/** The domain an administrator kept for a page, and which one is there. */
const DOMAIN = { id: "018f0000-0000-7000-8000-00000000a004", domain: "trip.example.org" };

/** A note that follows the data around it. */
const PARTY =
  "- Chairs for **{guests}**\n- Bread, salads and drinks: {total} at most\n- Ask the neighbours before {party_day}";

/** What the brief of the day said. */
const BRIEF =
  "**Today: the roofer comes at 2 pm.**\n\n- The attic still has to be cleared, under the old skylight.\n- The party is in the calendar, and nobody has ordered the chairs yet.\n- Nora wrote about the gutters: an answer before noon would help.\n\nIt stays dry until the evening.";

/** Code somebody could paste: the moon as it is today, drawn from the date alone. */
const MOON = `<svg id="moon" viewBox="-110 -110 220 220" style="display:block;margin:auto;max-width:190px"></svg>
<script>
  const month = 29.530588853, newMoon = Date.UTC(2000, 0, 6, 18, 14);
  const age = (((Date.now() - newMoon) / 864e5) % month) / month;
  const side = age < 0.5 ? 1 : 0, bulge = Math.cos(2 * Math.PI * age) * 100;
  document.getElementById("moon").innerHTML =
    '<circle r="100" fill="#3b3a55"/><path fill="#f4e9c8" d="M0 -100A100 100 0 0 ' + side + ' 0 100A' +
    Math.abs(bulge) + ' 100 0 0 ' + (bulge > 0 ? 1 - side : side) + ' 0 -100"/>';
</script>`;

/** How a picture is shown until somebody says otherwise. */
const AS_FIRST = { fit: "fill", blurred: false, veil: "medium", gone: false };

type Share = (typeof OTHERS)[number] & { id: string; can_change: boolean };
type Web = Item & { page_id: string };
type Mark = { item: string; by: string | null };
export type Tile = Item &
  Place & { kind: string; config: Item; marks: Mark[]; told?: boolean; faces?: PagePerson[] };
export type Page = Item & { id: string; tiles: Tile[] };
/** What a page looks like and holds: what going back to an earlier version changes (ADR-0291). */
type Was = { name: string; icon: unknown; colour: unknown; picture: unknown; tiles: Tile[] };
type Version = { id: string; changed_at: string; by_agent: boolean; going_back: boolean; was: Was };
/** What one does without waiting longer than this is one change. */
const TOGETHER_MS = 10 * 60_000;
const MOST_VERSIONS = 30;

const asItIs = ({ name, icon, colour, picture, tiles }: Page): Was =>
  structuredClone({
    name: text(name),
    icon: icon ?? null,
    colour: colour ?? null,
    picture: picture ?? null,
    tiles,
  });
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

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

const READ = "https://demo.example.test/api/v1/values";

export class DemoPages {
  private readonly pages: Page[] = [];
  private readonly shares = new Map<string, Share[]>();
  private readonly web = new Map<string, Web>();
  private readonly versions = new Map<string, Version[]>();
  /** The days the visitor did the habits of a widget. */
  private readonly habits = new Map<string, Record<string, string[]>>();
  /** What the widgets share (ADR-0285). */
  readonly values: DemoValues;

  /** `address`: that of the one page a visitor can open. */
  constructor(
    private readonly state: State,
    private readonly address: string,
    counted: (source: Item) => number | null = () => null,
    /** Asks the tables of the demo. */
    private readonly tables: (path: string, input: Item) => unknown = () => undefined,
    /** What the pages to begin with say, in the language of the page. */
    private readonly texts: () => StartTexts = () => ({}),
    /** Makes the text that is kept up to date on the page of the morning. */
    private readonly kept: () => string = () => "",
  ) {
    this.values = new DemoValues(state, () => this.pages, counted);
    // A recording made before them says nothing of these.
    const { features, preferences } = this.person();
    if (preferences) preferences.first_page ??= "";
    if (Array.isArray(features))
      for (const one of [
        "pages",
        "public_pages",
        "weather",
        "news",
        "maps",
        "page_embeds",
        "currency_rates",
        "kept_texts",
      ])
        if (!features.includes(one)) features.push(one);
  }

  private me(): PagePerson {
    const user = this.state.object("/api/v1/me")?.user;
    const { id, display_name, avatar } = isItem(user) ? user : {};
    const { drawn, picture_url } = isItem(avatar) ? avatar : {};
    const look = { drawn: text(drawn) || null, picture_url: text(picture_url) || null };
    return { user: text(id), name: text(display_name), avatar: look };
  }

  /** Everyone of the shared space. */
  private house(): PagePerson[] {
    const others = [NORA, ELIAS].map(({ user_id, name }) => ({
      user: user_id,
      name,
      avatar: { drawn: FACES[user_id], picture_url: null },
    }));
    return [this.me(), ...others];
  }

  /** Whom a widget of turns can name (ADR-0308): who sees the page, and everyone of the shared space. */
  private people(page: Page, q: string): PagePeople {
    const house = this.house();
    const shares = this.shares.get(page.id) ?? [];
    const whole = shares.some((s) => s.workspace_id !== null);
    const sees = (p: PagePerson) => p === house[0] || whole || shares.some((s) => s.user_id === p.user);
    const called = (p: PagePerson) => p.name.toLowerCase().includes(q.trim().toLowerCase());
    return {
      page: house.filter(sees).filter(called),
      spaces: [{ id: HOUSE.workspace_id, name: HOUSE.name, people: house.filter(called) }],
    };
  }

  /** Whether the visitor is told of their turns; nothing when they have none. */
  private toldOf(tile: Pick<Tile, "config"> & { told?: unknown }): boolean | undefined {
    const items = (tile.config.items ?? []) as { user?: string }[];
    return items.some((i) => i.user && i.user === this.me().user) ? tile.told !== false : undefined;
  }

  /** Those who take turns under their account. */
  private facesOf(config: Item): PagePerson[] {
    const items = (config.items ?? []) as { user?: string }[];
    return this.house().filter((p) => items.some((i) => i.user === p.user));
  }

  private person(): { features?: unknown; preferences?: Item } {
    const me = this.state.object("/api/v1/me");
    const user = isItem(me?.user) ? me.user : undefined;
    return { features: me?.features, preferences: isItem(user?.preferences) ? user.preferences : undefined };
  }

  /** The pages of the account that has a past; one shows a table. */
  fill(table: string | undefined) {
    const mine = this.make({ name: "My day", icon: "coffee", colour: "violet" });
    for (const kind of ["ask", "clock", "inbox", "agenda", "tasks"]) this.add(mine, { kind });
    this.place(mine, [
      [0, 0, 8, 7],
      [8, 0, 4, 3],
      [8, 3, 4, 4],
      [0, 7, 6, 6],
      [6, 7, 6, 6],
    ]);
    const house = this.make({ name: "House repairs", icon: "home", colour: "amber" });
    if (table) this.add(house, { kind: "table", config: { table_id: table } });
    this.add(house, {
      kind: "note",
      title: "To ask",
      config: { text: "Do the gutters come with the roof? And who takes the old tiles away?" },
    });
    this.place(house, [
      [0, 0, 8, 6],
      [8, 0, 4, 3],
    ]);
    // The assistant was asked for the time and two charts beside them: the page says so, and it can be taken back.
    const asked = asItIs(house);
    this.add(house, { kind: "clock" });
    if (table)
      this.add(house, {
        kind: "chart",
        title: "The prices side by side",
        config: {
          table_id: table,
          group_by: "company",
          measure: { field: "price", measure: "sum" },
        },
      });
    if (table)
      this.add(house, {
        kind: "chart",
        title: "Price quotes by status",
        config: { table_id: table, chart: "donut", group_by: "state" },
      });
    this.place(house, [
      [0, 0, 8, 6],
      [8, 0, 4, 3],
      [8, 3, 4, 3],
      [0, 6, 7, 8],
      [7, 6, 5, 8],
    ]);
    this.shares.set(house.id, [{ ...HOUSE, id: this.state.id(), can_change: true }]);
    this.sharesOf(house);
    this.keep(house, asked, { by_agent: true });
    const trip = this.make({ name: "Lisbon", icon: "plane", colour: "teal" });
    trip.picture = { ...AS_FIRST, id: this.state.uuid(), ready: "lisbon", veil: "light" };
    this.add(trip, { kind: "weather", config: { ...LISBON } });
    const leaves = new Date(Date.parse(this.state.now()) + LEAVES_IN * 86_400_000);
    this.add(trip, {
      kind: "countdown",
      config: { day: leaves.toISOString().slice(0, 10), symbol: "plane" },
    });
    const day = (n: number) => new Date(leaves.getTime() + n * 86_400_000).toISOString().slice(0, 10);
    this.values.make({
      label: "Stops",
      kind: "places",
      value: SIGHTS.map(({ name, lat, lon }, i) => ({ name, lat, lon, day: day(i >> 1) })),
      everywhere: false,
      pages: [trip.id],
    });
    this.add(trip, {
      kind: "map",
      title: "What to see",
      config: { values: ["stops"], way: "transit", me: true },
    });
    this.add(trip, { kind: "month" });
    this.add(trip, {
      kind: "checklist",
      title: "To pack",
      config: {
        items: ["Passports", "Walking shoes", "Plug adapter", "Sun cream", "A novel to read on the train"],
      },
    });
    this.tick(trip, 0, null);
    this.tick(trip, 2, NORA.name);
    this.add(trip, {
      kind: "timeline",
      title: "Day by day",
      config: {
        values: ["stops"],
        steps: [
          { text: "Trains booked", day: day(-LEAVES_IN - 3) },
          {
            text: "Train to Lisbon",
            day: day(0),
            time: "08:10",
            note: "Platform 4. The seats are together.",
          },
          { text: "Dinner by the river", day: day(1), time: "20:00", note: "Table for four" },
          { text: "Train home", day: day(4), time: "17:45" },
        ],
      },
    });
    this.add(trip, {
      kind: "currencies",
      config: { currency: "EUR", into: ["USD", "GBP", "CHF"], amount: 40 },
    });
    this.add(trip, { kind: "files" });
    this.place(trip, [
      [0, 0, 5, 5],
      [5, 0, 3, 5],
      [0, 5, 8, 11],
      [8, 0, 4, 7],
      [8, 7, 4, 9],
      [0, 16, 7, 10],
      [7, 16, 5, 5],
      [7, 21, 5, 5],
    ]);
    this.party();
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
    // A film its authors give to everyone (Blender Foundation, CC BY 3.0).
    this.add(glance, {
      kind: "media",
      title: "Film for tonight",
      config: { url: "https://www.youtube.com/watch?v=aqz-KE-bpKQ" },
    });
    this.add(glance, {
      kind: "timeline",
      title: "The weeks to come",
      config: { calendar: true, coming: true },
    });
    this.add(glance, { kind: "html", title: "The moon tonight", config: { html: MOON, outside: false } });
    this.add(glance, {
      kind: "habits",
      config: {
        items: [
          { text: "Read before sleeping" },
          { text: "Go for a run", times: 2 },
          { text: "Practise the guitar", times: 4 },
        ],
      },
    });
    const ago = (n: number) =>
      new Date(Date.parse(this.state.now()) - n * 86_400_000).toISOString().slice(0, 10);
    const kept = glance.tiles.at(-1)!;
    const [read, run, guitar] = kept.config.items as { id: string }[];
    this.habits.set(kept.id, {
      [read!.id]: [12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1].map(ago),
      [run!.id]: [17, 15, 10, 8, 3, 1].map(ago),
      [guitar!.id]: [9, 5, 2, 0].map(ago),
    });
    this.add(glance, {
      kind: "turns",
      config: {
        text: "Water the plants",
        items: [
          lineOf({ user: NORA.user_id, name: NORA.name }),
          lineOf(this.me()),
          lineOf({ user: ELIAS.user_id, name: ELIAS.name }),
          "Mia Berg",
        ],
        every: "week",
        each: 1,
        turn: { from: ago(2), first: NORA.name },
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
      [0, 15, 5, 7],
      [5, 15, 3, 5],
      [8, 15, 4, 7],
      [0, 22, 5, 6],
      [5, 22, 4, 6],
    ]);
    this.morning();
  }

  /** What the morning begins with: the brief of the day, what the members of the house said, the news, the lights, the
   *  shutters and what is on in town. */
  private morning() {
    const now = Date.parse(this.state.now());
    const at = (minutes: number) => new Date(now + minutes * 60_000).toISOString();
    this.state.put("/api/v1/me/brief", {
      brief: this.state.make("MorningBrief", {
        on: true,
        time: "07:30",
        timezone: "UTC",
        days: ["MO", "TU", "WE", "TH", "FR", "SA", "SU"],
        reads: ["calendar", "tasks", "mail"],
        next_at: at(22 * 60),
        last_at: at(-95),
      }),
      last: {
        run_id: this.state.uuid(),
        at: at(-95),
        text: BRIEF,
      },
    });
    const page = this.make({ name: "Each morning", icon: "book", colour: "teal" });
    this.add(page, { kind: "brief" });
    this.add(page, { kind: "space", config: { space_id: HOUSE.workspace_id } });
    this.add(page, { kind: "news", config: { feeds: READ_SITES, outside: true } });
    this.add(page, {
      kind: "devices",
      title: "At home",
      config: { home_id: OUR_HOME, devices: SHOWN },
    });
    this.add(page, { kind: "written", config: { automation_id: this.kept() } });
    this.place(page, [
      [0, 0, 6, 7],
      [6, 0, 6, 8],
      [0, 7, 6, 9],
      [6, 8, 6, 8],
      [0, 16, 6, 6],
    ]);
  }

  /** One number, one day and one place that every widget follows. */
  private party() {
    const page = this.make({ name: "Garden party", icon: "star", colour: "green" });
    const on = { everywhere: false, pages: [page.id] };
    const day = new Date(Date.parse(this.state.now()) + 40 * 86_400_000).toISOString().slice(0, 10);
    this.values.make({ label: "Guests", kind: "number", value: 24, shape: { min: 10, max: 60 }, ...on });
    this.values.make({
      label: "Price per guest",
      kind: "number",
      value: 18,
      shape: { unit: "EUR", min: 0 },
      ...on,
    });
    this.values.make({
      label: "Total",
      kind: "number",
      shape: { unit: "EUR" },
      source: { from: "formula", formula: "guests * price_per_guest + 120" },
      ...on,
    });
    const warm = this.values.make({
      label: "In the garden now",
      kind: "number",
      shape: { unit: "°C" },
      source: {
        from: "api",
        connection_id: this.values.connect(),
        path: "/v1/sensors/garden",
        pointer: "/now/temperature",
        every: 60,
      },
      ...on,
    });
    if (!(warm instanceof Refused))
      this.values.answer("POST", new URL(`${READ}/${String(warm.id)}/read`), {});
    this.values.make({ label: "Party day", kind: "date", value: day, ...on });
    this.values.make({
      label: "Town",
      kind: "place",
      value: { name: LISBON.place, lat: LISBON.lat, lon: LISBON.lon },
      ...on,
    });
    this.add(page, {
      kind: "values",
      title: "The party",
      config: { values: ["guests", "price_per_guest", "party_day", "town", "total", "in_the_garden_now"] },
    });
    this.add(page, { kind: "countdown", title: "Garden party", config: { day_value: "party_day" } });
    this.add(page, { kind: "weather", config: { place_value: "town" } });
    this.add(page, {
      kind: "note",
      title: "To order",
      config: { text: namesData(PARTY) },
    });
    this.add(page, {
      kind: "buttons",
      config: {
        buttons: [
          { name: "One more guest", act: "value", value: "guests", add: 1 },
          { name: "One less", act: "value", value: "guests", add: -1 },
          {
            name: "Ideas for the menu",
            act: "ask",
            text: "Which dishes can I prepare the day before the garden party?",
          },
        ],
      },
    });
    const vote = this.add(page, {
      kind: "poll",
      config: { text: "Which music?", items: ["Jazz", "Songs everyone knows", "A playlist each"] },
    });
    if (!(vote instanceof Refused)) {
      const poll = page.tiles.find((t) => t.kind === "poll")!;
      const [jazz, songs] = poll.config.items as { id: string }[];
      poll.marks = [
        { item: jazz!.id, by: ELIAS.name },
        { item: songs!.id, by: NORA.name },
        { item: songs!.id, by: null },
      ];
    }
    this.place(page, [
      [0, 0, 4, 10],
      [4, 0, 3, 5],
      [7, 0, 5, 5],
      [4, 5, 4, 7],
      [0, 10, 4, 3],
      [8, 5, 4, 7],
    ]);
  }

  /** The line at this place of the only checklist of a page is ticked. */
  private tick(page: Page, line: number, by: string | null) {
    const list = page.tiles.find((t) => t.kind === "checklist");
    const item = (list?.config.items as { id: string }[] | undefined)?.[line];
    if (list && item) list.marks.push({ item: item.id, by });
  }

  /** One line of a checklist, or one vote. */
  private item(page: Page, tile: Tile, input: Item): Page | Refused {
    const today = text(input.day) || this.state.now().slice(0, 10);
    if (tile.kind === "turns") {
      if (text(input.item) && turnNow(tile.config, today)?.who.id !== input.item)
        return new Refused("item", "changed");
      const turn = turnAfter(tile.config, text(input.turn), today, text(input.with) || undefined);
      if (!turn) return new Refused("turn", "invalid");
      tile.config = { ...tile.config, turn };
      return this.changed(page);
    }
    if (tile.kind === "habits") {
      const days = this.habits.get(tile.id) ?? {};
      this.habits.set(tile.id, ticked(days, text(input.item), today, input.on === true));
      return page;
    }
    const items = (tile.config.items ?? []) as { id: string; text: string }[];
    if (text(input.add)) {
      tile.config = { ...tile.config, items: this.lines([...items, { text: text(input.add) }]) };
      return this.changed(page);
    }
    const { item } = input;
    if (typeof item !== "string" || !items.some((i) => i.id === item)) return new Refused("item", "invalid");
    if (input.remove === true) tile.config = { ...tile.config, items: items.filter((i) => i.id !== item) };
    const poll = tile.kind === "poll";
    // A line is ticked for everyone; a vote is one's own, and takes the place of the last one.
    tile.marks = tile.marks.filter((m) =>
      poll ? m.by !== null || (tile.config.many === true && m.item !== item) : m.item !== item,
    );
    if (input.on === true) tile.marks.push({ item, by: null });
    return this.changed(page);
  }

  /** Lines and choices have a name of their own. */
  private lines(given: unknown): { id: string; text: string; times?: number; user?: string; group?: true }[] {
    return (Array.isArray(given) ? given : []).map((one: unknown) => {
      const said = isItem(one) ? one : { text: one };
      return {
        id: text(said.id) || this.state.uuid().replaceAll("-", "").slice(-10),
        text: text(said.text),
        ...(typeof said.times === "number" && said.times < 7 && { times: said.times }),
        ...(text(said.user) && { user: text(said.user) }),
        ...(said.group === true && { group: true as const }),
      };
    });
  }

  private configOf(input: Item): Item {
    const config = isItem(input.config) ? input.config : {};
    if (!("items" in config)) return config;
    const items = this.lines(config.items);
    if (input.kind !== "turns" && !isItem(config.turn)) return { ...config, items };
    // Whose turn it is can be said by their name: a line that is new has no other yet.
    const turn = isItem(config.turn) ? config.turn : {};
    const first = items.find((i) => i.id === turn.first) ?? items.find((i) => i.text === turn.first);
    const from = text(turn.from) || this.state.now().slice(0, 10);
    return { ...config, items, turn: { ...turn, from, first: (first ?? items[0])?.id } };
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
      access: "own",
      owner: null,
      shared: false,
      on_the_web: false,
      undo: null,
      spaces: [],
      tiles: [],
    }) as Page;
    const { features } = this.person();
    begin(page, text(input.start), {
      state: this.state,
      values: this.values,
      texts: this.texts,
      tables: this.tables,
      has: (part) => !Array.isArray(features) || features.includes(part),
      add: (to, tile, [x, y, w, h]) => {
        const there = new Set(to.tiles);
        this.add(to, tile);
        const one = to.tiles.find((t) => !there.has(t));
        if (one) Object.assign(one, { x, y, w, h });
        this.changed(to);
      },
    });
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
    const config = this.configOf(input);
    page.tiles.push(
      this.state.make("PageTile", {
        kind: kind.id,
        title: text(input.title) || null,
        colour: text(input.colour) || null,
        config,
        told: this.toldOf({ config }),
        faces: this.facesOf(config),
        marks: [],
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

  /** What a page was before a change: one done in one go joins the one before. */
  private keep(page: Page, was: Was, how: { by_agent?: boolean; going_back?: boolean } = {}) {
    const { by_agent = false, going_back = false } = how;
    const all = this.versions.get(page.id) ?? [];
    const now = this.state.now();
    const [last] = all;
    const joins =
      last &&
      !by_agent &&
      !going_back &&
      !last.by_agent &&
      !last.going_back &&
      Date.parse(now) - Date.parse(last.changed_at) < TOGETHER_MS;
    if (joins) last.changed_at = now;
    else all.unshift({ id: this.state.uuid(), changed_at: now, by_agent, going_back, was });
    this.versions.set(page.id, all.slice(0, MOST_VERSIONS));
    page.undo = by_agent ? all[0]!.id : null;
  }

  private history(page: Page) {
    let after = asItIs(page);
    return (this.versions.get(page.id) ?? []).flatMap(({ was, ...v }) => {
      const now = after;
      const there = (t: Tile) => now.tiles.find((n) => n.id === t.id);
      const shows = (t: Tile) => [t.title ?? null, t.colour ?? null, t.config];
      const at = (t: Tile) => [t.x, t.y, t.w, t.h];
      const stayed = was.tiles.filter(there);
      const changed = stayed.filter((t) => !same(shows(t), shows(there(t)!)));
      const change = {
        added: now.tiles.filter((t) => !was.tiles.some((w) => w.id === t.id)).length,
        removed: was.tiles.length - stayed.length,
        changed: changed.length,
        moved: stayed.filter((t) => !changed.includes(t) && !same(at(t), at(there(t)!))).length,
        looks: !same(
          [was.name, was.icon, was.colour, was.picture],
          [now.name, now.icon, now.colour, now.picture],
        ),
      };
      if (!change.looks && !change.added && !change.removed && !change.changed && !change.moved) return [];
      after = was;
      return [{ ...v, ...was, by: null, run_id: null, change, tiles: was.tiles.map(short) }];
    });
  }

  private goBack(page: Page, id: string | undefined): Page | undefined {
    const version = this.versions.get(page.id)?.find((v) => v.id === id);
    if (!version) return undefined;
    const now = asItIs(page);
    const was = structuredClone(version.was);
    // What was ticked since in a widget that is still there stays ticked.
    for (const tile of was.tiles) tile.marks = now.tiles.find((t) => t.id === tile.id)?.marks ?? tile.marks;
    Object.assign(page, was);
    this.keep(page, now, { going_back: true });
    return this.changed(page);
  }

  private sharesOf(page: Page) {
    const shares = this.shares.get(page.id) ?? [];
    page.shared = shares.length > 0;
    page.spaces = shares.flatMap((s) => s.workspace_id ?? []);
    const there = (one: (typeof OTHERS)[number]) =>
      shares.some((s) => s.user_id === one.user_id && s.workspace_id === one.workspace_id);
    return { shares, candidates: OTHERS.filter((one) => !there(one)) };
  }

  private share(method: string, page: Page, id: string | undefined, input: Item): unknown {
    const shares = this.shares.get(page.id) ?? [];
    if (method === "DELETE") {
      this.shares.set(
        page.id,
        shares.filter((s) => s.id !== id),
      );
      this.sharesOf(page);
      return null;
    }
    if (method === "PUT") {
      const who = (one: Omit<Share, "id" | "can_change">) =>
        one.user_id === (input.user_id ?? null) && one.workspace_id === (input.workspace_id ?? null);
      const known = shares.find(who);
      const other = OTHERS.find(who);
      if (known) known.can_change = input.can_change === true;
      else if (other)
        this.shares.set(page.id, [
          ...shares,
          this.state.make("PageShare", { ...other, can_change: input.can_change === true }) as Share,
        ]);
      else return new Refused("with", "invalid");
    }
    return this.sharesOf(page);
  }

  private publish(method: string, page: Page, input: Item): unknown {
    page.on_the_web = method !== "DELETE";
    if (method === "DELETE") {
      this.web.delete(page.id);
      return null;
    }
    const before = this.web.get(page.id);
    const domain = text(input.domain_id);
    if (domain && domain !== DOMAIN.id) return new Refused("domain_id", "invalid");
    if (domain && [...this.web.values()].some((w) => w.domain_id === domain && w.page_id !== page.id))
      return new Refused("domain_id", "domain_taken");
    const now = this.state.now();
    const web = this.state.make("PublicPage", {
      page_id: page.id,
      name: page.name,
      // The page anyone sees here is always the same one: nothing leaves this browser.
      url: this.address,
      address: this.address,
      domain_id: domain || null,
      domain: domain ? DOMAIN.domain : null,
      domain_reached: domain !== "",
      follows: input.follows === true,
      locked: input.locked === true,
      listed: input.listed === true,
      expires_at: text(input.expires_at) || null,
      opened: before?.opened ?? 0,
      outdated: false,
      created_at: before?.created_at ?? now,
      updated_at: now,
    }) as Web;
    this.web.set(page.id, web);
    return web;
  }

  /** The domains a page can be at. */
  domains(): unknown {
    const there = [...this.web.values()].find((w) => w.domain_id === DOMAIN.id);
    return [{ ...DOMAIN, reached: true, page_id: there?.page_id ?? null, taken: there !== undefined }];
  }

  /** The pages on the web. */
  published(): unknown {
    return [...this.web.values()].map((w) => {
      const page = this.pages.find((p) => p.id === w.page_id);
      return {
        ...w,
        name: page?.name ?? w.name,
        outdated: w.follows !== true && text(page?.updated_at) > text(w.updated_at),
      };
    });
  }

  /** What a visitor sees at the one address of the demo: the page of the house; `table` reads a table as it is shown,
   * or what its chart counts. */
  visited(table: (id: string, chart?: Item) => unknown): unknown {
    const page = this.pages.find((p) => p.icon === "home");
    if (!page) return undefined;
    const seen = new Set(contract.tiles.filter((k) => "public" in k && k.public).map((k) => k.id));
    const tiles = page.tiles
      .filter((t) => seen.has(t.kind))
      .map((t) =>
        t.kind === "table" || t.kind === "chart"
          ? {
              ...t,
              config: { table: table(text(t.config.table_id), t.kind === "chart" ? t.config : undefined) },
            }
          : t.kind === "checklist"
            ? { ...t, config: { ...t.config, done: t.marks.map((m) => m.item) } }
            : t,
      );
    return {
      locked: false,
      page: {
        locale: "en",
        shown: {
          name: page.name,
          icon: page.icon,
          colour: page.colour,
          tiles,
          values: this.values.onTheWeb(page),
        },
        pictures: {},
        weather: {},
        listed: false,
        copied_at: page.updated_at,
        pass: null,
      },
    };
  }

  /** Answers a request about pages; `undefined` when there is no such thing. What it changes of a page is kept first. */
  answer(method: string, url: URL, input: Item): unknown {
    const [, id, part, , last] = PATH.exec(url.pathname) ?? [];
    const page = this.pages.find((p) => p.id === id);
    const ticks = last === "/items" && (typeof input.on === "boolean" || "turn" in input);
    const quiet = ticks || last === "/turn-notices";
    if (!page || method === "GET" || quiet || ["shares", "public", "versions"].includes(part ?? ""))
      return this.act(method, url, input);
    const was = asItIs(page);
    const done = this.act(method, url, input);
    if (this.pages.includes(page) && !same(was, asItIs(page))) this.keep(page, was);
    return done;
  }

  private act(method: string, url: URL, input: Item): unknown {
    const [, id, part, tileId, items] = PATH.exec(url.pathname) ?? [];
    if (!id) {
      if (method === "POST") return text(input.name) ? this.make(input) : new Refused("name", "required");
      return this.pages.map((page) => ({ ...page, tiles: page.tiles.map(short) }));
    }
    const at = this.pages.findIndex((p) => p.id === id);
    const page = this.pages[at];
    if (!page) return undefined;
    if (part === "shares") return this.share(method, page, tileId, input);
    if (part === "public") return this.publish(method, page, input);
    if (part === "people") return this.people(page, url.searchParams.get("q") ?? "");
    if (part === "versions") return tileId ? this.goBack(page, tileId) : this.history(page);
    if (part === "picture") {
      const known = isItem(page.picture) ? page.picture : null;
      if (method === "DELETE") page.picture = null;
      // No file can be sent to the demo: one of those that are ready, or how the one there is shown.
      else if (input.file_id || !(known || input.ready)) return new Refused("file_id", "invalid");
      else
        page.picture = { ...AS_FIRST, ...known, ...input, id: input.ready ? this.state.uuid() : known?.id };
      return this.changed(page);
    }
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
      if (items === "/habits") return { days: this.habits.get(tile.id) ?? {} };
      if (items === "/turn-notices") {
        tile.told = input.on === true;
        return page;
      }
      if (items) return this.item(page, tile, input);
      if (method === "DELETE") page.tiles.splice(i, 1);
      else looks(tile, input, ["title", "colour"]);
      if (isItem(input.config)) {
        tile.config = this.configOf(input);
        const left = new Set(((tile.config.items ?? []) as { id: string }[]).map((i) => i.id));
        tile.marks = tile.marks.filter((m) => left.has(m.item));
        tile.told = this.toldOf(tile);
        tile.faces = this.facesOf(tile.config);
      }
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
