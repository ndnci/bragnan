import { describe, expect, it } from "vitest";
import openapi from "@bragnan/sdk/openapi.json";
import { DemoApi } from "./api";
import { Contract, type ApiDocument } from "./contract";

const document: ApiDocument = openapi;
const contract = new Contract(document);
const at = (path: string) => new URL(`http://demo.test/api/v1/values${path}`);
const make = () =>
  new DemoApi({ responses: {} }, [], "2026-04-20T10:00:00Z", {
    contract: document,
    unknownReply: () => "This is a demo.",
    now: Date.parse("2026-04-20T10:00:00Z"),
    cards: true,
  });

interface PageValue {
  id: string;
  name: string;
  value: unknown;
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
const all = (api: DemoApi) => said<PageValue[]>(api, "GET", "");

describe("the data that the pages of the demo share", () => {
  it("is made, changed and deleted as the API promises", async () => {
    const api = make();
    const before = (await all(api)).length;
    const seats = await said<PageValue>(api, "POST", "", {
      label: "Seats left",
      kind: "number",
      value: 8,
      shape: { min: 0, max: 20 },
    });
    expect(seats).toMatchObject({ name: "seats_left", value: 8 });
    expect(await said<PageValue>(api, "PATCH", `/${seats.id}`, { value: 5 })).toMatchObject({ value: 5 });
    expect(send(api, "PATCH", `/${seats.id}`, { value: 21 }).status, "more than the most").toBe(422);
    expect(await all(api)).toHaveLength(before + 1);
    expect(send(api, "DELETE", `/${seats.id}`).status).toBe(204);
    expect(await all(api)).toHaveLength(before);
    expect(send(api, "PATCH", `/${seats.id}`, { value: 5 }).status).toBe(404);
  });

  it("follows what it is computed from, which cannot be deleted meanwhile", async () => {
    const api = make();
    const seats = await said<PageValue>(api, "POST", "", { label: "Seats", kind: "number", value: 4 });
    const cost = await said<PageValue>(api, "POST", "", {
      label: "Cost",
      kind: "number",
      source: { from: "formula", formula: "seats * 15" },
    });
    expect(cost.value).toBe(60);
    await said(api, "PATCH", `/${seats.id}`, { value: 6 });
    expect((await all(api)).find((v) => v.id === cost.id)?.value).toBe(90);
    expect(send(api, "DELETE", `/${seats.id}`).status, "its formula still needs it").toBe(422);
    expect(send(api, "DELETE", `/${cost.id}`).status).toBe(204);
    expect(send(api, "DELETE", `/${seats.id}`).status).toBe(204);
  });
});
