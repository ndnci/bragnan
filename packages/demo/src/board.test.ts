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

const RUNS = [
  run("r1", "What should I pack?", "Trip to Lisbon"),
  run("r2", "Where does the garden stand?"),
  run("r3", "Which tasks are due?"),
];

function make(runs = RUNS) {
  const options = {
    contract: document,
    unknownReply: () => "This is a demo.",
    arrangements: () => [
      { id: "presence", text: "The sphere in the middle, and one answer." },
      { id: "classic", text: "The conversation as a thread, like a messenger. No sphere." },
    ],
    uuid: () => "new",
    cards: true,
    now: Date.parse("2026-04-20T10:00:00Z"),
  };
  const api = new DemoApi({ responses: {} }, runs, "2026-04-20T10:00:00Z", options);
  const cards = () => api.cards() as Item[];
  return { api, cards, wait: (ms: number) => (options.now += ms) };
}

describe("every request of the demo", () => {
  it("lists the topics as the API describes them, filtered and sorted", async () => {
    const { api } = make();
    const read = async (q: string) =>
      (await api.handle("GET", at(`/api/v1/runs/topics${q}`), null).json()) as {
        total: number;
        topics: Item[];
      };
    const all = await read("?sort=last_asked&limit=50");
    expect(contract.problem(contract.find("GET", "/api/v1/runs/topics")!.answer!, all)).toBeNull();
    expect(all.total).toBe(3);
    expect((await read("?sort=title&ascending=true")).topics.map((t) => t.title)).toEqual([
      "Trip to Lisbon",
      "Where does the garden stand",
      "Which tasks are due",
    ]);
    expect((await read("?q=garden")).topics.map((t) => t.run_id)).toEqual(["r2"]);
    expect((await read("?states=unread")).topics.map((t) => t.run_id)).toEqual(["r3"]);
  });

  it("says that nothing is interpreted in the demo", async () => {
    const { api } = make();
    const body = JSON.stringify({ text: "Bonjour", from: "fr", to: "en" });
    const made = (await api.handle("POST", at("/api/v1/voice/interpret"), body).json()) as { run: Item };
    expect(await api.stream(at(`/api/v1/runs/${String(made.run.id)}/events/stream`))).toContain(
      "This is a demo.",
    );
  });

  it("suggests the arrangements that share words with what is described", async () => {
    const { api } = make();
    const ask = async (question: string) => {
      const body = JSON.stringify({ question, screen: "wide" });
      const made = (await api.handle("POST", at("/api/v1/me/layouts/suggest"), body).json()) as { run: Item };
      return api.stream(at(`/api/v1/runs/${String(made.run.id)}/events/stream`));
    };
    expect(await ask("a conversation like in a messenger")).toContain("- classic: The conversation");
    expect(await ask("purple")).toContain("This is a demo.");
  });

  it("lists the last requests, each of which opens with its topic", async () => {
    const { api } = make();
    const read = async (q: string) =>
      (await api.handle("GET", at(`/api/v1/runs/recent${q}`), null).json()) as Item[];
    const recent = await read("?limit=20");
    expect(contract.problem(contract.find("GET", "/api/v1/runs/recent")!.answer!, recent)).toBeNull();
    expect(recent.map((r) => r.run_id)).toEqual(["r1", "r2", "r3"]);
    for (const r of recent)
      expect(api.handle("GET", at(`/api/v1/runs/${String(r.run_id)}/topic`), null).status).toBe(200);
    expect((await read("?q=garden&limit=20")).map((r) => r.run_id)).toEqual(["r2"]);
    expect(await read("?limit=1")).toHaveLength(1);
  });

  it("finds a request by its words, and by what is remembered of it", async () => {
    const { api, cards } = make();
    const found = (await api.handle("GET", at("/api/v1/runs/search?q=garden+stand"), null).json()) as Item[];
    expect(contract.problem(contract.find("GET", "/api/v1/runs/search")!.answer!, found)).toBeNull();
    expect(found.map((r) => r.run_id)).toEqual(["r2"]);
    const body = JSON.stringify({ question: "that thing about the garden" });
    const made = (await api.handle("POST", at("/api/v1/runs/find"), body).json()) as { run: Item };
    const said = api.stream(at(`/api/v1/runs/${String(made.run.id)}/events/stream`));
    expect(said).toContain("](/requests/r2)");
    expect(said).not.toContain("](/requests/r3)");
    // It is no topic of its own.
    expect(cards()).toHaveLength(3);
  });
});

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

  it("deletes a request and leaves the others of its topic", async () => {
    const { api, cards, wait } = make();
    const send = (method: string, path: string) => api.handle(method, at(path), "{}").status;
    api.handle("POST", at("/api/v1/runs"), JSON.stringify({ text: "And for the rain?", context_id: "trip" }));
    expect(send("DELETE", "/api/v1/runs/new")).toBe(409);
    wait(60_000);
    expect(send("DELETE", "/api/v1/runs/new")).toBe(204);
    expect(cards()[0]).toMatchObject({ title: "Trip to Lisbon", run_id: "r1", requests: 1 });
    const topic = (await api.handle("GET", at("/api/v1/runs/r1/topic"), null).json()) as { requests: Item[] };
    expect(topic.requests.map((r) => r.run_id)).toEqual(["r1"]);
    expect(send("GET", "/api/v1/runs/new/topic")).toBe(404);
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

  it("keeps every recorded question of a topic, in the order they were asked", async () => {
    const older = ["r4", "r5"].map((id) => run(id, `Question ${id}`, "Trip to Lisbon"));
    const { api, cards, wait } = make([...RUNS, ...older]);
    const shown = async (id: string) =>
      (
        (await api.handle("GET", at(`/api/v1/runs/${id}/topic`), null).json()) as { requests: Item[] }
      ).requests.map((r) => r.run_id);
    expect(cards()[0]).toMatchObject({ run_id: "r1", requests: 3 });
    expect(await shown("r4")).toEqual(["r5", "r4", "r1"]);
    wait(60_000);
    api.handle("POST", at("/api/v1/runs"), JSON.stringify({ text: "And if it rains?", context_id: "trip" }));
    expect(await shown("new")).toEqual(["r5", "r4", "r1", "new"]);
  });

  it("asks a message again in other words, and goes from one version to the other", async () => {
    const { api, cards, wait } = make();
    const topicOf = async (run: string) =>
      (await api.handle("GET", at(`/api/v1/runs/${run}/topic`), null).json()) as { requests: Item[] };
    const shown = async (run: string) => (await topicOf(run)).requests.map((r) => r.run_id);
    wait(60_000);
    api.handle(
      "POST",
      at("/api/v1/runs"),
      JSON.stringify({ text: "What should I read there?", edits: "r1" }),
    );
    wait(60_000);
    expect(await shown("new")).toEqual(["new"]);
    expect((await topicOf("new")).requests[0]!.versions).toEqual(["r1", "new"]);
    expect(cards()[0]).toMatchObject({ title: "Trip to Lisbon", run_id: "new", requests: 2 });
    expect(api.handle("POST", at("/api/v1/runs/r1/version"), null).status).toBe(204);
    expect(await shown("r1")).toEqual(["r1"]);
    expect(cards()[0]).toMatchObject({ run_id: "r1" });
    expect(api.handle("POST", at("/api/v1/runs/r2/version"), null).status).toBe(404);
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
