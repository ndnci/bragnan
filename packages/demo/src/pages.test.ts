import { describe, expect, it } from "vitest";
import openapi from "@bragnan/sdk/openapi.json";
import { moved } from "@bragnan/client/grid";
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
    expect(send(api, "POST", `/${day!.id}/tiles`, { kind: "agenda" }).status).toBe(422);
    expect(send(api, "POST", `/${day!.id}/tiles`, { kind: "nothing" }).status).toBe(422);
  });
});
