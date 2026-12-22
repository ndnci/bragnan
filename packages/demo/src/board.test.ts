import { describe, expect, it } from "vitest";
import openapi from "@bragnan/sdk/openapi.json";
import { DemoApi } from "./api";
import { Contract, type ApiDocument, type Item } from "./contract";
import type { RecordedRun } from "./types";

const document: ApiDocument = openapi;
const contract = new Contract(document);
const at = (path: string) => new URL(`http://demo.test${path}`);

const event = (type: string, payload: Item) => `event: ${type}\ndata: ${JSON.stringify({ payload })}\n\n`;
const run = (id: string, request: string, title?: string): RecordedRun => ({
  request,
  created: JSON.stringify({ run: { id, conversation_id: "c1", status: "queued" } }),
  events: [
    event("run.status", { status: "running" }),
    ...(title ? [event("context.routed", { context_id: "trip", title })] : []),
    event("step.created", {
      step_id: `${id}-s`,
      kind: "tool",
      tool: "recall",
      title: "Recall",
      status: "running",
    }),
    event("step.updated", { step_id: `${id}-s`, status: "succeeded" }),
    event("run.status", { status: "succeeded" }),
  ].join(""),
});

function make() {
  const runs = [
    run("r1", "What should I pack?", "Trip to Lisbon"),
    run("r2", "Where does the garden stand?"),
    run("r3", "Which tasks are due?"),
  ];
  const options = {
    contract: document,
    unknownReply: () => "This is a demo.",
    uuid: () => "new",
    cards: true,
    now: Date.parse("2026-04-20T10:00:00Z"),
  };
  const api = new DemoApi({ responses: {} }, runs, "2026-04-20T10:00:00Z", options);
  const cards = () => api.cards() as Item[];
  return { api, cards, wait: (ms: number) => (options.now += ms) };
}

describe("the cards of the demo", () => {
  it("has requests at work side by side, as the API describes cards", async () => {
    const { api, cards, wait } = make();
    const answer = (await api.handle("GET", at("/api/v1/runs/board"), null).json()) as unknown;
    const asked = contract.find("GET", "/api/v1/runs/board")!;
    expect(contract.problem(asked.answer!, answer)).toBeNull();
    expect(cards().map((c) => [c.title, c.state])).toEqual([
      ["Trip to Lisbon", "queued"],
      ["Where does the garden stand", "queued"],
      ["Which tasks are due", "unread"],
    ]);
    wait(5_000);
    expect(cards().map((c) => c.state)).toEqual(["running", "running", "unread"]);
    expect(cards()[0]!.steps).toHaveLength(1);
    wait(60_000);
    expect(cards().map((c) => c.state)).toEqual(["unread", "unread", "unread"]);
  });

  it("reads, stops and puts away", () => {
    const { api, cards } = make();
    const send = (method: string, path: string) => api.handle(method, at(path), "{}").status;
    expect(send("POST", "/api/v1/runs/r1/seen")).toBe(204);
    expect(cards()[0]!.state).toBe("done");
    send("POST", "/api/v1/runs/r2/cancel");
    expect(cards()[1]!.state).toBe("stopped");
    expect(send("DELETE", "/api/v1/runs/board/r3")).toBe(204);
    expect(cards()).toHaveLength(2);
  });

  it("adds a question to the topic it goes on with", async () => {
    const { api, cards, wait } = make();
    wait(1_000);
    api.handle("POST", at("/api/v1/runs"), JSON.stringify({ text: "And for the rain?", context_id: "trip" }));
    expect(cards()).toHaveLength(3);
    expect(cards()[0]).toMatchObject({ title: "Trip to Lisbon", run_id: "new", requests: 2 });
    const topic = (await api.handle("GET", at("/api/v1/runs/new/topic"), null).json()) as {
      requests: Item[];
    };
    expect(topic.requests.map((r) => r.question)).toEqual(["What should I pack?", "And for the rain?"]);
    wait(1_000);
    api.handle("POST", at("/api/v1/runs"), JSON.stringify({ text: "Something else" }));
    expect(cards()).toHaveLength(4);
  });

  it("plays what was just sent from its start, however late the page opens it, then goes on", () => {
    const { api, wait } = make();
    api.handle("POST", at("/api/v1/runs"), JSON.stringify({ text: "And for the rain?", context_id: "trip" }));
    const sent = at("/api/v1/runs/new/events/stream");
    wait(9_000);
    expect(api.happened(sent)).toBe(0);
    wait(9_000);
    expect(api.happened(sent)).toBeGreaterThan(0);
  });

  it("does not play again what already happened, even once its card was put away", () => {
    const { api, wait } = make();
    const r1 = at("/api/v1/runs/r1/events/stream");
    expect(api.happened(r1)).toBe(0);
    wait(3_000);
    expect(api.happened(r1)).toBe(2);
    expect(api.happened(at("/api/v1/runs/unknown/events/stream"))).toBe(0);
    wait(60_000);
    expect(api.happened(r1)).toBeGreaterThan(5);
    api.handle("DELETE", at("/api/v1/runs/board/trip"), null);
    expect(api.happened(r1)).toBe(Infinity);
  });
});
