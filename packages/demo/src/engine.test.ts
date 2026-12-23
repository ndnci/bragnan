// cspell:ignore Cdone
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import openapi from "@bragnan/sdk/openapi.json";
import { follow } from "@bragnan/client";
import { DemoApi, demoFetch, demoStreaming } from "./engine";
import { Contract, type ApiDocument, type Item } from "./contract";

const contract: ApiDocument = openapi;
const blank = (schema: string) => new Contract(contract).blank({ $ref: `#/components/schemas/${schema}` });
const recorded = (body: unknown) => ({ status: 200, type: "application/json", body: JSON.stringify(body) });
const task = (id: string, status: string) => ({ ...(blank("TaskRow") as Item), id, status });
const event = (id: number, type: string, payload: unknown) =>
  `id: ${id}\nevent: ${type}\ndata: ${JSON.stringify({ payload })}\n\n`;

const HOME = "https://demo.invalid";
const make = (emptyLists = false) =>
  new DemoApi(
    {
      responses: {
        "GET /api/v1/tasks?place=all&review=true&status=todo%2Cin_progress": recorded([task("t9", "todo")]),
        "GET /api/v1/tasks?place=all&review=false&sort=position&status=todo%2Cin_progress%2Cdone": recorded([
          task("t1", "todo"),
          task("t2", "done"),
        ]),
        "GET /api/v1/memory/items?limit=200": recorded([{ ...(blank("MemoryItem") as Item), id: "m1" }]),
      },
    },
    [
      {
        request: "Which tasks are due this week?",
        created: JSON.stringify({ run: { id: "r1", status: "queued" }, message: { id: "m", content: "x" } }),
        events:
          event(1, "run.status", { status: "running" }) +
          event(2, "message.created", { role: "assistant", content: "Two tasks,\nthis week and the next." }) +
          event(3, "run.status", { status: "succeeded" }),
      },
    ],
    "2026-04-20T10:00:00Z",
    { contract, unknownReply: () => "This is a demo.", emptyLists, now: Date.parse("2026-04-20T10:00:00Z") },
  );

const ids = async (api: DemoApi, path: string) => {
  const answer = await demoFetch(api)(`${HOME}${path}`);
  return answer.ok ? ((await answer.json()) as Item[]).map((v) => v.id) : answer.status;
};

describe("an app that asks otherwise than the page that was recorded", () => {
  beforeEach(() => void vi.spyOn(console, "warn").mockImplementation(() => undefined));
  afterEach(() => vi.restoreAllMocks());

  it("gets the list asked in another order, or by pages of another size", async () => {
    expect(await ids(make(), "/api/v1/memory/items?limit=30")).toEqual(["m1"]);
    expect(await ids(make(), "/api/v1/tasks?status=todo%2Cdone&sort=due&limit=200")).toEqual(["t1", "t2"]);
  });

  it("gets only what its filters keep, and never a list of something else", async () => {
    expect(await ids(make(), "/api/v1/tasks?status=done&sort=due")).toEqual(["t2"]);
    expect(await ids(make(), "/api/v1/tasks?status=todo&review=true")).toEqual(["t9"]);
    expect(await ids(make(), "/api/v1/tasks?status=cancelled")).toBe(404);
  });

  it("gets nothing after the end of a list", async () => {
    expect(await ids(make(), "/api/v1/memory/items?limit=30&before=2026-04-19T00:00:00Z")).toEqual([]);
  });

  it("gets an empty list for one that was never recorded, when it says so", async () => {
    expect(await ids(make(), "/api/v1/approvals")).toBe(404);
    expect(await ids(make(true), "/api/v1/approvals")).toEqual([]);
  });

  it("writes with the body of its requests", async () => {
    const api = make();
    const answer = await demoFetch(api)(`${HOME}/api/v1/tasks/t1`, {
      method: "PATCH",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ status: "done" }),
    });
    expect(answer.status).toBe(200);
    expect(await ids(api, "/api/v1/tasks?status=todo&review=false")).toEqual([]);
  });
});

describe("a stream read as it arrives", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  const read = (path: string, until: (type: string) => boolean) => {
    const told: { type: string; data: string }[] = [];
    const ctl = new AbortController();
    const over = follow(
      `${HOME}${path}`,
      async () => ({}),
      (e) => void told.push({ type: e.event, data: e.data }),
      { f: demoStreaming(make()), signal: ctl.signal, stop: () => told.some((e) => until(e.type)) },
    );
    return { told, ctl, over };
  };

  it("plays a request in its time, a few words at once", async () => {
    const { told, ctl, over } = read("/api/v1/runs/r1/events/stream", () => false);
    await vi.advanceTimersByTimeAsync(300);
    expect(told.map((e) => e.type)).toEqual(["run.status", "message.delta"]);
    await vi.advanceTimersByTimeAsync(1_000);
    expect(told.at(-1)!.data).toContain("succeeded");
    const typed = told.filter((e) => e.type === "message.delta");
    expect(typed.map((e) => (JSON.parse(e.data) as { text: string }).text).join("")).toBe(
      "Two tasks,\nthis week and the next.",
    );
    ctl.abort();
    await over;
    expect(vi.getTimerCount()).toBe(0);
  });

  it("follows the cards until it is left", async () => {
    const { told, ctl, over } = read("/api/v1/runs/board/stream", () => false);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(told.map((e) => e.type)).toEqual(["board"]);
    ctl.abort();
    await over;
    expect(vi.getTimerCount()).toBe(0);
  });

  it("says when there is none", async () => {
    const { told, over } = read("/api/v1/runs/unknown/events/stream", () => false);
    await over;
    expect(told).toEqual([]);
  });
});
