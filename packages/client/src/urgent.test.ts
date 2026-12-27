import { describe, expect, it } from "vitest";
import { applyEvent, emptyRun, type RunView } from "./run";
import { givesWay, urgentRule, waitsWords } from "./urgent";

const after = (v: RunView, payload: Record<string, unknown>) =>
  applyEvent(v, "run.status", JSON.stringify({ seq: 1, payload }));

describe("a request that lets an urgent one go first", () => {
  it("says which one, until it goes on", () => {
    const to = { id: "u", request: "Where is\nmy passport?" };
    const asked = after(emptyRun, { status: "running", pause_requested: true, gives_way_to: to });
    expect(asked).toMatchObject({ pausing: true, givesWay: { id: "u", request: "Where is my passport?" } });
    const stopped = after(asked, { status: "paused", gives_way_to: to });
    expect(stopped).toMatchObject({ phase: "paused", pausing: false, givesWay: { id: "u" } });
    expect(after(stopped, { status: "queued" }).givesWay).toBeNull();
  });

  it("is not one the person paused", () => {
    expect(after(emptyRun, { status: "paused" }).givesWay).toBeNull();
  });

  it("shortens what the urgent one was asked", () => {
    expect(givesWay({ gives_way_to: { id: "u", request: "a".repeat(100) } })?.request).toHaveLength(60);
    expect(givesWay({ gives_way_to: { id: "u", request: null } })).toEqual({
      id: "u",
      request: "",
      result: false,
    });
  });

  it("reads a choice it does not know as the first one", () => {
    expect([urgentRule("needed"), urgentRule("later"), urgentRule(undefined)]).toEqual([
      "needed",
      "all",
      "all",
    ]);
  });
});

describe("requests that work together", () => {
  it("says whose result it waits for, until it goes on", () => {
    const waits = after(emptyRun, {
      status: "paused",
      waits_for: { id: "h", request: "Compare the hotels" },
    });
    expect(waits.givesWay).toEqual({ id: "h", request: "Compare the hotels", result: true });
    expect(waitsWords(waits.givesWay!)).toEqual({ key: "waitsFor", request: "Compare the hotels" });
    expect(after(waits, { status: "queued" }).givesWay).toBeNull();
    // The urgent one comes first.
    const both = givesWay({
      gives_way_to: { id: "u" },
      waits_for: { id: "h", request: "Compare the hotels" },
    });
    expect(both).toMatchObject({ id: "u", result: false });
    expect(waitsWords(both!).key).toBe("givesWayUnnamed");
  });

  it("keeps who handed it over", () => {
    const handed = after(emptyRun, { status: "queued", handed_by: { id: "p", request: "Plan the trip" } });
    expect(after(handed, { status: "running" }).handedBy).toEqual({ id: "p", request: "Plan the trip" });
    expect(after(emptyRun, { status: "queued", handed_by: null }).handedBy).toBeNull();
  });
});
