import { describe, expect, it } from "vitest";
import { DemoApi, key } from "./api";
import { daysSince, shiftDates } from "./dates";
import { blocks, pieces } from "./events";
import type { DemoAccount, RecordedRun } from "./types";

const at = (path: string) => new URL(`http://demo.test${path}`);
const recorded = (body: unknown) => ({ status: 200, type: "application/json", body: JSON.stringify(body) });

const account: DemoAccount = {
  responses: {
    "GET /api/v1/me": recorded({ id: "u1", display_name: "Alex Demo", locale: "en" }),
    "GET /api/v1/tasks?place=all&status=todo": recorded([{ id: "t1", title: "Renew the passport" }]),
    "GET /api/v1/tasks/t1": recorded({ id: "t1", title: "Renew the passport" }),
    "GET /api/v1/memory/items?limit=50": recorded({ items: [{ id: "m1", content: "Allergic to cats" }] }),
  },
};

const run: RecordedRun = {
  request: "Which tasks are due this week?",
  created: JSON.stringify({ run: { id: "r1", status: "queued" }, message: { id: "msg1", content: "x" } }),
  events: 'id: 1\nevent: run.status\ndata: {"payload":{"status":"succeeded"}}\n\n',
};

const make = () =>
  new DemoApi(account, [run], "2026-04-20T10:00:00Z", {
    unknownReply: () => "This is a demo.",
    now: Date.parse("2026-04-20T12:00:00Z"),
    uuid: (() => {
      let n = 0;
      return () => `new-${++n}`;
    })(),
  });

async function body(r: Response) {
  return r.status === 204 ? null : ((await r.json()) as unknown);
}

describe("reads", () => {
  it("keys sort the query", () => {
    expect(key("get", at("/api/v1/tasks?status=todo&place=all"))).toBe(
      "GET /api/v1/tasks?place=all&status=todo",
    );
  });

  it("answers from the recording, by query or by path", async () => {
    const api = make();
    expect(await body(api.handle("GET", at("/api/v1/tasks?status=todo&place=all"), null))).toEqual([
      { id: "t1", title: "Renew the passport" },
    ]);
    expect(await body(api.handle("GET", at("/api/v1/me?fresh=1"), null))).toMatchObject({ id: "u1" });
    expect(api.handle("GET", at("/api/v1/vault/items"), null).status).toBe(404);
  });

  it("moves dates by the whole days since the recording", () => {
    expect(daysSince("2026-04-20T10:00:00Z", Date.parse("2026-05-01T09:00:00Z"))).toBe(11);
    expect(shiftDates({ due: "2026-04-22", at: "2026-04-20T08:30:00Z", n: 3, t: "text" }, 11)).toEqual({
      due: "2026-05-03",
      at: "2026-05-01T08:30:00.000Z",
      n: 3,
      t: "text",
    });
  });
});

describe("writes stay in memory", () => {
  it("a new item joins every list of its collection", async () => {
    const api = make();
    const created = api.handle("POST", at("/api/v1/memory/items"), JSON.stringify({ content: "Likes figs" }));
    expect(created.status).toBe(201);
    expect(await body(created)).toMatchObject({ id: "new-1", content: "Likes figs" });
    const list = (await body(api.handle("GET", at("/api/v1/memory/items?limit=50"), null))) as {
      items: unknown[];
    };
    expect(list.items).toHaveLength(2);
  });

  it("a change shows in the item and in its lists; a removal too", async () => {
    const api = make();
    api.handle("PATCH", at("/api/v1/tasks/t1"), JSON.stringify({ title: "Renew both passports" }));
    expect(await body(api.handle("GET", at("/api/v1/tasks/t1"), null))).toMatchObject({
      title: "Renew both passports",
    });
    const list = (await body(
      api.handle("GET", at("/api/v1/tasks?place=all&status=todo"), null),
    )) as unknown[];
    expect(list[0]).toMatchObject({ title: "Renew both passports" });
    expect(api.handle("DELETE", at("/api/v1/tasks/t1"), null).status).toBe(204);
    expect(await body(api.handle("GET", at("/api/v1/tasks?place=all&status=todo"), null))).toEqual([]);
    expect(api.handle("GET", at("/api/v1/tasks/t1"), null).status).toBe(404);
  });

  it("a new language is announced to the page", () => {
    const api = make();
    const seen: string[] = [];
    api.on((e) => seen.push(e.locale));
    api.handle("PATCH", at("/api/v1/me"), JSON.stringify({ locale: "fr" }));
    expect(seen).toEqual(["fr"]);
  });

  it("signing out and in", () => {
    const api = make();
    api.handle("POST", at("/api/v1/auth/logout"), null);
    expect(api.handle("GET", at("/api/v1/me"), null).status).toBe(401);
    api.handle("POST", at("/api/v1/auth/login"), JSON.stringify({ email: "a@b.c", password: "x" }));
    expect(api.handle("GET", at("/api/v1/me"), null).status).toBe(200);
  });
});

describe("the chat", () => {
  it("replays a recorded request", async () => {
    const api = make();
    const r = api.handle(
      "POST",
      at("/api/v1/runs"),
      JSON.stringify({ text: " which tasks are due this week? " }),
    );
    expect(await body(r)).toMatchObject({ run: { id: "r1" } });
    expect(api.stream(at("/api/v1/runs/r1/events/stream"))).toBe(run.events);
  });

  it("answers any other request as a demo", async () => {
    const api = make();
    const r = (await body(
      api.handle("POST", at("/api/v1/runs"), JSON.stringify({ text: "Book a flight" })),
    )) as {
      run: { id: string };
      message: { content: string };
    };
    expect(r.message.content).toBe("Book a flight");
    const events = blocks(api.stream(at(`/api/v1/runs/${r.run.id}/events/stream`)) ?? "");
    expect(events.map((e) => e.type)).toEqual(["run.status", "message.created", "run.status"]);
    expect(JSON.parse(events[1]?.data ?? "{}")).toMatchObject({ payload: { content: "This is a demo." } });
  });

  it("an answer is typed a few words at a time", () => {
    const text = "Pack light, book the train early and check the passport dates.";
    expect(pieces(text).join("")).toBe(text);
    expect(pieces(text).length).toBeGreaterThan(1);
  });
});
