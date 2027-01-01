// cspell:ignore Demandé demande Toits Couverture Jardins Blanchet
import { describe, expect, it } from "vitest";
import openapi from "@bragnan/sdk/openapi.json";
import { DemoApi } from "./api";
import { Contract, type ApiDocument, type Item } from "./contract";

const document: ApiDocument = openapi;
const contract = new Contract(document);
const at = (path: string) => new URL(`http://demo.test/api/v1/tables${path}`);

const make = (shown?: (text: string) => string) =>
  new DemoApi({ responses: {} }, [], "2026-04-20T10:00:00Z", {
    contract: document,
    unknownReply: () => "This is a demo.",
    now: Date.parse("2026-04-20T10:00:00Z"),
    cards: true,
    shown,
  });

async function said<T>(api: DemoApi, method: string, path: string, body?: unknown): Promise<T> {
  const response = api.handle(method, at(path), body === undefined ? null : JSON.stringify(body));
  expect(response.ok, `${method} ${path}: ${response.status}`).toBe(true);
  const answer = (await response.json()) as T;
  const promised = contract.find(method, at(path).pathname)?.answer;
  expect(promised && contract.problem(promised, answer), `${method} ${path}`).toBeNull();
  return answer;
}

type Table = { id: string; name: string; rows: number; fields: Item[]; views: Item[] };
type Page = { rows: { id: string; cells: Item }[]; total: number };
const names = (page: Page) => page.rows.map((r) => r.cells.company);

describe("the tables of the demo", () => {
  it("answers as the API promises", async () => {
    const api = make();
    const [quotes] = await said<Table[]>(api, "GET", "");
    expect(quotes).toMatchObject({ name: "Quotes for the house", rows: 6 });
    const detail = await said<Table>(api, "GET", `/${quotes!.id}`);
    expect(detail.fields.map((f) => f.key)).toContain("deposit");
    const page = await said<Page>(api, "POST", `/${quotes!.id}/rows/find`, { conditions: [], sort: [] });
    expect(page.total).toBe(6);
    expect(page.rows[0]!.cells).toMatchObject({ price: 7850, deposit: 2355 });
    await said(api, "GET", `/${quotes!.id}/rows/${page.rows[0]!.id}`);
  });

  it("keeps a table on the home screen", async () => {
    const api = make();
    const [quotes] = await said<Table[]>(api, "GET", "");
    expect(await said(api, "GET", "/pins")).toEqual([]);
    const pin = (pinned: boolean) =>
      api.handle("PUT", at(`/${quotes!.id}/pin`), JSON.stringify({ view_id: null, pinned }));
    expect(pin(true).ok).toBe(true);
    expect(await said(api, "GET", "/pins")).toMatchObject([{ table_id: quotes!.id, count: 6 }]);
    expect(pin(false).ok).toBe(true);
    expect(await said(api, "GET", "/pins")).toEqual([]);
    expect(await said(api, "GET", "/imports")).toEqual([]);
  });

  it("finds, sorts and adds up", async () => {
    const api = make();
    const [quotes] = await said<Table[]>(api, "GET", "");
    const find = (body: Item) => said<Page>(api, "POST", `/${quotes!.id}/rows/find`, body);
    const state = (value: string) => ({ field: "state", op: "is", value });
    expect(names(await find({ conditions: [state("asked")] }))).toHaveLength(2);
    expect(names(await find({ conditions: [state("accepted"), state("declined")], any: true }))).toHaveLength(
      2,
    );
    expect(names(await find({ conditions: [{ field: "price", op: "more", value: 7000 }] }))).toHaveLength(2);
    expect(
      names(await find({ conditions: [{ field: "visit", op: "at_least", value: "today" }] })),
    ).toHaveLength(2);
    expect(names(await find({ search: "pierre" }))).toEqual(["Pierre & Pin"]);
    // What is empty is last, both ways.
    for (const descending of [true, false]) {
      const sorted = await find({ sort: [{ field: "price", descending }] });
      expect(sorted.rows.at(-1)!.cells.price).toBeUndefined();
    }
    const summary = await said<{ total: Item; groups: Item[] }>(api, "POST", `/${quotes!.id}/summary`, {
      group_by: "state",
      measures: [{ field: "price", measure: "sum" }],
    });
    expect(summary.total).toMatchObject({ count: 6, measures: [27_550] });
    expect(summary.groups.map((g) => g.value)).toEqual(["asked", "received", "accepted", "declined"]);
    // Each group again by a second column, and a point for each row that has both numbers.
    const crossed = await said<{ groups: Item[]; parts: Item[]; points: number[][] }>(
      api,
      "POST",
      `/${quotes!.id}/summary`,
      { group_by: "company", split_by: "state", points: ["price", "price"], measures: [] },
    );
    expect(crossed.parts.reduce((sum, p) => sum + Number(p.count), 0)).toBe(6);
    expect(crossed.parts).toContainEqual(expect.objectContaining({ split: "accepted", count: 1 }));
    expect(crossed.points.every(([x, y]) => x === y)).toBe(true);
    expect(crossed.points.length).toBeGreaterThan(3);
  });

  it("keeps what one writes, computes again and says what changed", async () => {
    const api = make();
    const [quotes] = await said<Table[]>(api, "GET", "");
    const rows = `/${quotes!.id}/rows`;
    const { created } = await said<{ created: string[] }>(api, "POST", rows, {
      rows: [{ cells: { Company: "New one", price: 1000, state: "Received" } }],
    });
    await said(api, "POST", rows, { rows: [{ id: created[0], cells: { price: 2000 } }] });
    const { row, events } = await said<{ row: { cells: Item }; events: Item[] }>(
      api,
      "GET",
      `${rows}/${created[0]}`,
    );
    expect(row.cells).toMatchObject({ state: "received", price: 2000, deposit: 600 });
    expect(events.map((e) => e.kind)).toEqual(["changed", "created"]);
    expect(events[0]!.data).toEqual({ price: [1000, 2000] });
    expect(await said(api, "POST", `${rows}/delete`, { rows: created })).toEqual({ deleted: 1 });
  });

  it("makes a table with the columns asked for", async () => {
    const api = make();
    const made = await said<Table>(api, "POST", "", {
      name: "Prospects",
      fields: [
        { name: "Name", kind: "text" },
        { name: "State", kind: "choice", options: { choices: [{ name: "New", color: "blue" }] } },
      ],
    });
    expect(made.fields.map((f) => f.key)).toEqual(["name", "state"]);
    await said(api, "POST", `/${made.id}/rows`, { rows: [{ cells: { name: "Ada", state: "New" } }] });
    const found = await said<Item[]>(api, "GET", "/search?q=ada");
    expect(found).toMatchObject([{ table_name: "Prospects", title: "Ada" }]);
  });

  it("changes a table, its columns and its views, and forgets them", async () => {
    const api = make();
    const [quotes] = await said<Table[]>(api, "GET", "");
    const table = `/${quotes!.id}`;
    const gone = (path: string) => {
      const { status } = api.handle("DELETE", at(path), null);
      expect(status, path).toBe(contract.find("DELETE", at(path).pathname)!.status);
    };
    expect(await said(api, "PATCH", table, { name: "Quotes" })).toMatchObject({ name: "Quotes" });

    const added = await said<Item>(api, "POST", `${table}/fields`, { name: "Phone", kind: "phone" });
    const changed = await said<Item>(api, "PATCH", `${table}/fields/${String(added.id)}`, { name: "Mobile" });
    expect(changed).toMatchObject({ field: { key: "phone", name: "Mobile" }, emptied: 0 });
    gone(`${table}/fields/${String(added.id)}`);

    const view = await said<Item>(api, "POST", `${table}/views`, { name: "Mine", kind: "grid", config: {} });
    const renamed = await said<Item>(api, "PATCH", `${table}/views/${String(view.id)}`, { name: "Ours" });
    expect(renamed).toMatchObject({ id: view.id, name: "Ours" });
    gone(`${table}/views/${String(view.id)}`);

    // A file cannot be made here: the page says so.
    expect(api.handle("POST", at(`${table}/export`), "{}").status).toBe(403);
    gone(table);
    expect(await said<Table[]>(api, "GET", "")).toHaveLength(1);
  });

  it("is in the language of the page, which finds its words", async () => {
    const api = make((text) => (text === "Asked" ? "Demandé" : text));
    const [quotes] = await said<Table[]>(api, "GET", "");
    const { fields } = await said<Table>(api, "GET", `/${quotes!.id}`);
    expect(JSON.stringify(fields)).toContain("Demandé");
    expect((await said<Page>(api, "POST", `/${quotes!.id}/rows/find`, { search: "demande" })).total).toBe(2);
  });
});
