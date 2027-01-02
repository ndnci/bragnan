// cspell:ignore Invitados invitados
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import fiction from "@bragnan/i18n/messages/demo/en.json";
import openapi from "@bragnan/sdk/openapi.json";
import { moved } from "@bragnan/client/grid";
import { START_RULES, STARTS } from "@bragnan/client/pages";
import { DemoApi } from "./api";
import { Contract, type ApiDocument } from "./contract";

const document: ApiDocument = openapi;
const contract = new Contract(document);
const at = (path: string) => new URL(`http://demo.test/api/v1/pages${path}`);
const make = () =>
  new DemoApi({ responses: {} }, [], "2026-04-20T10:00:00Z", {
    contract: document,
    unknownReply: () => "This is a demo.",
    now: Date.parse("2026-04-20T10:00:00Z"),
    cards: true,
  });

interface Tile {
  id: string;
  kind: string;
  x: number;
  y: number;
  w: number;
  h: number;
  config?: unknown;
}
interface Page {
  id: string;
  name: string;
  tiles: Tile[];
}

const send = (api: DemoApi, method: string, path: string, body?: unknown) =>
  api.handle(method, at(path), body === undefined ? null : JSON.stringify(body));

async function said<T>(api: DemoApi, method: string, path: string, body?: unknown): Promise<T> {
  const response = send(api, method, path, body);
  expect(response.ok, `${method} ${path}: ${response.status}`).toBe(true);
  const answer = (await response.json()) as T;
  const promised = contract.find(method, at(path).pathname)?.answer;
  expect(promised && contract.problem(promised, answer), `${method} ${path}`).toBeNull();
  return answer;
}

describe("the pages of the demo", () => {
  it("answers as the API promises, and keeps what is arranged", async () => {
    const api = make();
    const [day, house] = await said<Page[]>(api, "GET", "");
    expect(day!.tiles).toHaveLength(5);
    expect(house!.tiles.map((t) => t.kind)).toContain("table");

    const made = await said<Page>(api, "POST", "", { name: "Trip" });
    expect(made.tiles).toEqual([]);
    await said(api, "POST", `/${made.id}/tiles`, { kind: "note", config: { text: "Tickets" } });
    const two = await said<Page>(api, "POST", `/${made.id}/tiles`, { kind: "agenda" });
    // Side by side: the second goes to the first room there is.
    expect(two.tiles.map((t) => [t.x, t.y])).toEqual([
      [0, 0],
      [4, 0],
    ]);
    const places = moved(two.tiles, two.tiles[1]!.id, 0, 0);
    const put = await said<Page>(api, "PUT", `/${made.id}/places`, { places });
    expect(put.tiles.map((t) => t.kind)).toEqual(["agenda", "note"]);

    await said(api, "PATCH", `/${made.id}`, { name: "Trip to Lisbon", colour: "teal" });
    const tile = `/${made.id}/tiles/${put.tiles[0]!.id}`;
    await said(api, "PATCH", tile, { title: "This week" });
    expect((await said<Page>(api, "DELETE", tile)).tiles).toHaveLength(1);
    expect(send(api, "DELETE", `/${made.id}`).status).toBe(204);
    expect(send(api, "GET", `/${made.id}`).status).toBe(404);
  });

  it("refuses what the server refuses", async () => {
    const api = make();
    const [day] = await said<Page[]>(api, "GET", "");
    expect(send(api, "POST", "", { name: " " }).status).toBe(422);
    expect(send(api, "POST", `/${day!.id}/tiles`, { kind: "inbox" }).status).toBe(422);
    expect(send(api, "POST", `/${day!.id}/tiles`, { kind: "nothing" }).status).toBe(422);
  });

  it("shares one, and puts it on the web", async () => {
    const api = make();
    // The one of the house begins shared with its space.
    const [day, house, lisbon] = await said<Page[]>(api, "GET", "");
    interface Shares {
      shares: { id: string; name: string; can_change: boolean }[];
      candidates: { user_id: string | null; workspace_id: string | null; name: string }[];
    }
    const shares = `/${day!.id}/shares`;
    const [{ user_id, workspace_id, name }] = (await said<Shares>(api, "GET", shares)).candidates as [
      Shares["candidates"][number],
    ];
    const shared = await said<Shares>(api, "PUT", shares, { user_id, workspace_id, can_change: true });
    expect(shared.shares).toMatchObject([{ name, can_change: true }]);
    expect(shared.candidates.map((c) => c.name)).not.toContain(name);
    expect(send(api, "DELETE", `${shares}/${shared.shares[0]!.id}`).status).toBe(204);
    expect((await said<Shares>(api, "GET", shares)).shares).toEqual([]);

    await said(api, "PUT", `/${house!.id}/public`, { follows: true, locked: false, listed: false });
    const mine = await api.handle("GET", new URL("http://demo.test/api/v1/me/public-pages"), null).json();
    expect(mine).toMatchObject([{ page_id: house!.id, follows: true }]);

    // A domain opens one page: the second one is refused.
    const domains = async () =>
      (await api.handle("GET", new URL("http://demo.test/api/v1/me/page-domains"), null).json()) as {
        id: string;
        taken: boolean;
        page_id: string | null;
      }[];
    const [kept] = await domains();
    expect(kept).toMatchObject({ taken: false, page_id: null });
    await said(api, "PUT", `/${house!.id}/public`, { domain_id: kept!.id });
    expect(await domains()).toMatchObject([{ taken: true, page_id: house!.id }]);
    expect(send(api, "PUT", `/${lisbon!.id}/public`, { domain_id: kept!.id }).status).toBe(422);
    expect(send(api, "DELETE", `/${house!.id}/public`).status).toBe(204);
  });

  it("shows a visitor the one page there is, without what is private", async () => {
    const api = make();
    const visit = (slug: string) =>
      api.handle("POST", new URL("http://demo.test/api/v1/shared/page"), JSON.stringify({ slug }));
    const answer = visit("demo");
    expect(answer.status).toBe(200);
    const seen = (await answer.json()) as { locked: boolean; page: { shown: { tiles: Tile[] } } };
    expect(contract.problem(contract.find("POST", "/api/v1/shared/page")!.answer!, seen)).toBeNull();
    expect(seen.locked).toBe(false);
    expect(seen.page.shown.tiles.map((t) => t.kind)).toEqual(["table", "note", "clock", "chart", "chart"]);
    const chart = seen.page.shown.tiles.at(-2)!.config as {
      table: { fields: object[]; summary: { groups: object[] } };
    };
    expect(chart.table.fields).toHaveLength(2);
    expect(chart.table.summary.groups).toContainEqual({ value: "Pierre & Pin", count: 1, measures: [4200] });
    expect(visit("another").status).toBe(404);
  });
});

describe("the days of the account that has a past", () => {
  const get = async <T>(api: DemoApi, path: string): Promise<T> => {
    const url = new URL(`http://demo.test/api/v1${path}`);
    const response = api.handle("GET", url, null);
    expect(response.status, path).toBe(200);
    const answer = (await response.json()) as T;
    const promised = contract.find("GET", url.pathname)?.answer;
    expect(promised && contract.problem(promised, answer), path).toBeNull();
    return answer;
  };
  const lived = () => {
    const recorded = (body: unknown) => ({
      status: 200,
      type: "application/json",
      body: JSON.stringify(body),
    });
    const blank = (schema: string) => contract.blank(contract.schema(schema)) as object;
    const calendar = {
      ...blank("CalendarInfo"),
      id: "0198c0de-0129-7000-8000-000000000001",
      is_primary: true,
    };
    const people = ["Nora Blake", "Sam Rivera"].map((name, i) => ({
      ...blank("PersonRow"),
      entity_id: `0198c0de-0129-7000-8000-00000000001${i}`,
      name,
    }));
    return new DemoApi(
      {
        responses: {
          "GET /api/v1/calendar/accounts": recorded({ accounts: [], calendars: [calendar], providers: {} }),
          "GET /api/v1/people": recorded(people),
          "GET /api/v1/budgets": recorded({ currency: "USD", budgets: [] }),
          "GET /api/v1/usage?days=30": recorded([]),
        },
      },
      [],
      "2026-04-20T10:00:00Z",
      {
        contract: document,
        unknownReply: () => "This is a demo.",
        now: Date.parse("2026-04-20T10:00:00Z"),
        cards: true,
      },
    );
  };

  it("fills every widget, in the shape of the API", async () => {
    const api = lived();
    expect(await get<unknown[]>(api, "/reminders?soon=true")).toHaveLength(3);
    expect(await get<unknown[]>(api, "/automations")).toHaveLength(3);
    expect(await get<unknown[]>(api, "/people/birthdays?days=60")).toHaveLength(2);
    expect((await get<{ goals: unknown[] }>(api, "/goals")).goals).toHaveLength(2);
    expect((await get<{ messages: unknown[] }>(api, "/mail/unread")).messages).toHaveLength(4);
    expect((await get<{ accounts: unknown[] }>(api, "/bank")).accounts).toHaveLength(2);
    expect((await get<{ lines: unknown[] }>(api, "/bank/lines?q=cafe")).lines).toHaveLength(1);
    expect((await get<{ lines: unknown[] }>(api, "/bank/lines?way=in")).lines).toHaveLength(1);
    expect(await get<unknown[]>(api, "/health-data/days?from=2026-04-18&to=2026-04-20")).toHaveLength(3);
    // The phone app asks for all of them, without a first and a last day.
    expect((await get<unknown[]>(api, "/health-data/days")).length).toBeGreaterThan(3);
    const spent = (await get<{ day: string; cost_micros: number }[]>(api, "/usage?days=31"))
      .filter((d) => d.day.startsWith("2026-04"))
      .reduce((sum, d) => sum + d.cost_micros, 0);
    const { budgets } = await get<{ budgets: { spent_micros: number }[] }>(api, "/budgets");
    expect(budgets[0]!.spent_micros).toBe(spent);
  });

  it("reads any days of the calendar, and keeps what is added", async () => {
    const api = lived();
    const read = async (from: string, to: string) => {
      const path = `/calendar/events?from=${from}T00:00:00.000Z&to=${to}T00:00:00.000Z`;
      return (await get<{ occurrences: { title: string }[] }>(api, path)).occurrences.map((o) => o.title);
    };
    expect(await read("2026-04-20", "2026-04-21")).toEqual([
      "Garden plan with Leo",
      "Lunch with Sam",
      "Order the seeds",
    ]);
    expect(await read("2026-05-01", "2026-05-03")).toEqual(["Train to Lisbon"]);
    const event = {
      title: "Dentist",
      start: "2026-05-02T18:00:00Z",
      end: "2026-05-02T19:00:00Z",
      all_day: false,
    };
    const added = api.handle(
      "POST",
      new URL("http://demo.test/api/v1/calendar/events"),
      JSON.stringify(event),
    );
    expect(added.ok).toBe(true);
    expect(await read("2026-05-01", "2026-05-03")).toEqual(["Train to Lisbon", "Dentist"]);
  });

  it("has a picture behind the trip, shown otherwise or taken off, and takes no file", async () => {
    const api = make();
    const all = await said<(Page & { picture?: { id: string; ready?: string; veil: string } | null })[]>(
      api,
      "GET",
      "",
    );
    const trip = all.find((p) => p.picture)!;
    const at = `/${trip.id}/picture`;
    expect(trip.picture!.ready).toBe("lisbon");
    const faded = await said<typeof trip>(api, "PUT", at, { veil: "strong" });
    expect(faded.picture).toMatchObject({ id: trip.picture!.id, veil: "strong", fit: "fill" });
    const sea = await said<typeof trip>(api, "PUT", at, { ready: "sea" });
    expect(sea.picture).toMatchObject({ ready: "sea", veil: "strong" });
    expect(sea.picture!.id).not.toBe(trip.picture!.id);
    expect(send(api, "PUT", at, { file_id: trip.id }).status).toBe(422);
    expect((await said<typeof trip>(api, "DELETE", at)).picture).toBeNull();
  });

  it("ticks lines for everyone and counts one vote for each person", async () => {
    type Marked = {
      kind: string;
      id: string;
      config: { items: { id: string; text: string }[] };
      marks: object[];
    };
    type Listing = { id: string; name: string; tiles: Marked[] };
    const api = make();
    const pages = await said<Listing[]>(api, "GET", "");
    const of = (name: string, kind: string) => {
      const page = pages.find((p) => p.name === name)!;
      return { page, tile: page.tiles.find((t) => t.kind === kind)! };
    };
    const change = async (page: Listing, tile: Marked, body: object) => {
      const now = await said<Listing>(api, "PATCH", `/${page.id}/tiles/${tile.id}/items`, body);
      return now.tiles.find((t) => t.id === tile.id)!;
    };
    const { page, tile: list } = of("Lisbon", "checklist");
    expect(list.marks).toHaveLength(2);
    const more = await change(page, list, { add: "Tickets" });
    expect(more.config.items.at(-1)!.text).toBe("Tickets");
    const ticked = await change(page, list, { item: more.config.items.at(-1)!.id, on: true });
    expect(ticked.marks).toHaveLength(3);

    const { page: party, tile: poll } = of("Garden party", "poll");
    const voted = await change(party, poll, { item: poll.config.items[2]!.id, on: true });
    expect(voted.marks).toHaveLength(3);
    expect(voted.marks).toContainEqual({ item: poll.config.items[2]!.id, by: null });
  });

  it("finds who can have a turn, and tells them or not", async () => {
    type People = {
      page: { user: string; name: string }[];
      spaces: { name: string; people: { name: string }[] }[];
    };
    type Turns = { id: string; kind: string; told?: boolean; config: { items: object[]; with?: string[] } };
    type Listing = { id: string; name: string; tiles: Turns[] };
    const me = { user: { id: "0198c0de-0001-7000-8000-00000000000a", display_name: "Alex Demo" } };
    const answered = { status: 200, type: "application/json", body: JSON.stringify(me) };
    const api = new DemoApi({ responses: { "GET /api/v1/me": answered } }, [], "2026-04-20T10:00:00Z", {
      contract: document,
      unknownReply: () => "",
      now: Date.parse("2026-04-20T10:00:00Z"),
      cards: true,
    });
    const page = (await said<Listing[]>(api, "GET", "")).find((p) =>
      p.tiles.some((t) => t.kind === "turns"),
    )!;
    const turns = page.tiles.find((t) => t.kind === "turns")!;
    expect(turns.told).toBe(true);
    const quiet = await said<Listing>(api, "PUT", `/${page.id}/tiles/${turns.id}/turn-notices`, {
      on: false,
    });
    expect(quiet.tiles.find((t) => t.id === turns.id)!.told).toBe(false);

    const all = await said<People>(api, "GET", `/${page.id}/people`);
    expect(all.page.length).toBeGreaterThan(0);
    expect(all.spaces[0]!.people.length).toBeGreaterThan(1);
    const some = await said<People>(api, "GET", `/${page.id}/people?q=nora`);
    expect(some.spaces[0]!.people).toHaveLength(1);
  });

  it("puts a page back as it was, and forth again", async () => {
    const api = make();
    type Version = { id: string; by_agent: boolean; going_back: boolean; change: Record<string, unknown> };
    const pages = await said<Page[]>(api, "GET", "");
    const house = pages.find((p) => p.name === "House repairs")!;
    const versions = () => said<Version[]>(api, "GET", `/${house.id}/versions`);
    // The assistant changed it last: the page says so.
    const [agent] = await versions();
    expect(agent).toMatchObject({ by_agent: true, change: { added: 3, removed: 0 } });
    expect((await said<Page & { undo: string }>(api, "GET", `/${house.id}`)).undo).toBe(agent!.id);

    // Two changes in one go are one.
    const clock = house.tiles.find((t) => t.kind === "clock")!;
    await said<Page>(api, "DELETE", `/${house.id}/tiles/${clock.id}`);
    const renamed = await said<Page & { undo: string | null }>(api, "PATCH", `/${house.id}`, {
      name: "Repairs",
    });
    expect(renamed.undo).toBeNull();
    const [mine, ...others] = await versions();
    expect(others).toHaveLength(1);
    expect(mine).toMatchObject({ by_agent: false, change: { removed: 1, looks: true } });

    const back = await said<Page>(api, "POST", `/${house.id}/versions/${mine!.id}/restore`);
    expect([back.name, back.tiles.length]).toEqual(["House repairs", house.tiles.length]);
    const [last] = await versions();
    expect(last!.going_back).toBe(true);
    const forth = await said<Page>(api, "POST", `/${house.id}/versions/${last!.id}/restore`);
    expect([forth.name, forth.tiles.length]).toEqual(["Repairs", house.tiles.length - 1]);
  });

  it("has a timeline with steps, some of them behind, and the days of the stops", async () => {
    type Listing = {
      name: string;
      tiles: { kind: string; config: { steps?: object[]; values?: string[] } }[];
    };
    const pages = await said<Listing[]>(make(), "GET", "");
    const line = pages.find((p) => p.name === "Lisbon")!.tiles.find((t) => t.kind === "timeline")!;
    expect(line.config.values).toEqual(["stops"]);
    expect(line.config.steps).toHaveLength(4);
  });

  it("says each of its words in the language of the visitor", () => {
    const source = readFileSync(new URL("./pages.ts", import.meta.url), "utf8");
    const begins = source.slice(source.indexOf("fill(table"), source.indexOf("private tick("));
    const said = new Set(
      Object.values(fiction).flatMap((subject) => Object.values(subject as Record<string, unknown>)),
    );
    const words = [
      ...begins.matchAll(/\b(?:name|title|label|text|note): "([^"]+)"/g),
      ...[...begins.matchAll(/\bitems: \[([^\]]*)\]/g)].flatMap((m) => [...m[1]!.matchAll(/"([^"]+)"/g)]),
    ].map((m) => m[1]!);
    expect(words.length).toBeGreaterThan(30);
    // The addresses of the shortcuts are the names of their owners, and nobody translates a person's name.
    const names = ["Old Town Library", "Riverside Nursery", "Mia Berg"];
    expect(words.filter((w) => !said.has(w) && !names.includes(w))).toEqual([]);
  });
});

describe("what a page of the demo begins with", () => {
  type Value = {
    name: string;
    label: string;
    value?: unknown;
    problem?: string | null;
    reading?: unknown;
    pages: string[];
  };
  const valuesOf = async (api: DemoApi, page: string) =>
    (await (
      api.handle("GET", new URL(`http://demo.test/api/v1/values?page=${page}`), null) as Response
    ).json()) as Value[];

  it.each(STARTS)("%s is there as the contract has it, and filled", async (start) => {
    const api = make();
    const page = await said<Page>(api, "POST", "", { name: "New", start });
    const rule = START_RULES.find((s) => s.id === start)!;
    const byPlace = (a: number[], b: number[]) => a[1]! - b[1]! || a[0]! - b[0]!;
    expect(page.tiles.map((t) => [t.x, t.y, t.w, t.h])).toEqual(
      rule.tiles.map((t) => [...t.at]).sort(byPlace),
    );
    expect(JSON.stringify(page)).not.toMatch(/"[@~]\w|[^{]\{\w+\}[^}]/);
    for (const v of await valuesOf(api, page.id))
      // A city is the person's to choose, and an API is read once a screen shows what it says.
      if (v.label !== "My city" && !v.reading) expect(v.value, `${start}: ${v.label}`).not.toBeNull();
  });

  it("adds up, and never shares its data with another page of the same kind", async () => {
    const api = make();
    const [one, two] = [
      await said<Page>(api, "POST", "", { name: "May", start: "budget" }),
      await said<Page>(api, "POST", "", { name: "June", start: "budget" }),
    ];
    const first = await valuesOf(api, one.id);
    expect(first.map((v) => v.value)).toEqual(expect.arrayContaining([1500, 1008.8, expect.closeTo(491.2)]));
    const names = (all: Value[], id: string) => all.filter((v) => v.pages.includes(id)).map((v) => v.name);
    const second = names(await valuesOf(api, two.id), two.id);
    expect(second).toHaveLength(3);
    expect(second.filter((n) => names(first, one.id).includes(n))).toEqual([]);
  });

  it("speaks the language of the page", async () => {
    const api = new DemoApi({ responses: {} }, [], "2026-04-20T10:00:00Z", {
      contract: document,
      unknownReply: () => "",
      now: Date.parse("2026-04-20T10:00:00Z"),
      starts: () => ({ event: { guests: "Invitados", list: "{guests} x" } }),
    });
    const page = await said<Page>(api, "POST", "", { name: "Fiesta", start: "event" });
    expect((await valuesOf(api, page.id)).map((v) => v.name)).toContain("invitados");
    expect(JSON.stringify(page)).toContain("{{invitados}} x");
  });
});
