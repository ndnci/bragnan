import { describe, expect, it } from "vitest";
import { isOver, news, progressOf, stateOf, stepOf, timeLeft, toneOf, type RequestCard } from "./cards";
import { stagesOf } from "./stages";

const card = (c: Partial<RequestCard> = {}): RequestCard => ({
  id: "t1",
  context_id: "t1",
  title: "Trip to Lisbon",
  run_id: "r1",
  conversation_id: "c1",
  question: "What should I pack?",
  state: "running",
  status: "running",
  plan: null,
  steps: [],
  requests: 1,
  asked_at: "2026-12-20T10:00:00Z",
  created_at: "2026-12-20T10:00:00Z",
  finished_at: null,
  ...c,
});
const stages = (c: RequestCard) => stagesOf(progressOf(c), (s) => s.tool ?? s.kind);

describe("the cards of the requests", () => {
  it("says where a request is at in its steps", () => {
    const plan = [
      { title: "Look", status: "done" },
      { title: "Compare", status: "in_progress" },
      { title: "Write", status: "pending" },
    ];
    expect(stepOf(stages(card({ plan })))).toEqual({ at: 3, count: 5 });
    expect(stages(card({ plan })).map((s) => s.state)).toEqual(["done", "done", "now", "todo", "todo"]);
    expect(stepOf(stages(card({ plan, status: "succeeded", state: "unread" }))).at).toBe(5);
    // Nothing done yet: it is reading the message.
    expect(stepOf(stages(card({ state: "queued", status: "queued" })))).toEqual({ at: 1, count: 2 });
  });

  it("groups the actions that follow each other, and keeps quiet about the inner ones", () => {
    const step = (id: string, tool: string, status = "succeeded") => ({
      id,
      tool,
      status,
      kind: "tool",
      title: tool,
    });
    const steps = [
      step("1", "update_plan"),
      step("2", "recall"),
      step("3", "recall"),
      step("4", "list_tasks", "running"),
    ];
    expect(stages(card({ steps })).map((s) => s.state)).toEqual(["done", "done", "now", "todo"]);
  });

  it("knows what is over, and takes a state it does not know for one that is", () => {
    expect(isOver(card())).toBe(false);
    expect(isOver(card({ state: "waiting" }))).toBe(false);
    expect(isOver(card({ state: "blocked" }))).toBe(true);
    expect(stateOf(card({ state: "archived" }))).toBe("done");
    expect(toneOf(card({ state: "unread" }))).toBe("new");
  });

  it("knows how much of its time a private conversation has left", () => {
    const kept = { last_at: "2026-12-20T10:00:00Z", deleted_at: "2026-12-21T10:00:00Z" };
    const at = (time: string) => timeLeft(kept, Date.parse(time));
    expect(at("2026-12-20T10:00:00Z")).toBe(1);
    expect(at("2026-12-20T22:00:00Z")).toBe(0.5);
    expect(at("2026-12-22T10:00:00Z")).toBe(0);
    // Clocks that disagree, and dates that say nothing.
    expect(at("2026-12-20T09:00:00Z")).toBe(1);
    expect(timeLeft({ last_at: kept.last_at, deleted_at: kept.last_at }, Date.parse(kept.last_at))).toBe(0);
  });

  it("tells what changed for the person, never what was already so", () => {
    const before = [card(), card({ run_id: "r2", state: "unread" })];
    const now = [card({ state: "unread" }), card({ run_id: "r2", state: "unread" })];
    expect(news(before, now).map((c) => c.run_id)).toEqual(["r1"]);
    expect(news(before, [card({ state: "done" })])).toEqual([]);
    // First seen already over: nothing happened in front of the person.
    expect(news([], now)).toEqual([]);
  });
});
