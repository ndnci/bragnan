import { describe, expect, it } from "vitest";
import { broken, hasPoints, isChecking, readCheck } from "./check";
import { applyEvent, emptyRun } from "./run";
import { stagesOf } from "./stages";

const said = (state: string, holds: (boolean | null)[] = []) => ({
  state,
  corrections: 1,
  points: holds.map((h, i) => ({ text: `Point ${i}`, holds: h, why: h === false ? "Ham." : null })),
});
const at = (state: string, more: object = {}) =>
  stagesOf(
    {
      phase: "running",
      steps: [],
      plan: [],
      approvals: [],
      text: "",
      check: readCheck(said(state, [true])),
      ...more,
    },
    () => "web",
  ).map((s) => `${s.id}:${s.state}`);

describe("the check of an answer", () => {
  it("reads what the server says, and nothing it does not know", () => {
    const check = readCheck(said("checking", [true, false, null]))!;
    expect(check.points.map((p) => p.holds)).toEqual([true, false, null]);
    expect(broken(check)).toEqual([{ text: "Point 1", holds: false, why: "Ham.", quote: null }]);
    expect(readCheck({ state: "dancing" })).toBeNull();
    expect(readCheck({ state: "done", points: [{ text: 3 }, null, "x"] })!.points).toEqual([]);
    expect(hasPoints(readCheck(said("unavailable", [true])))).toBe(false);
    expect([isChecking(check), isChecking(null)]).toEqual([true, false]);
  });

  it("comes with the events of the request", () => {
    const view = applyEvent(emptyRun, "run.check", JSON.stringify({ payload: said("done", [true]) }));
    expect(view.check?.state).toBe("done");
    expect(applyEvent(view, "run.check", JSON.stringify({ payload: {} })).check?.state).toBe("done");
  });

  it("is a step of the request, between its work and its answer", () => {
    expect(at("listing")).toEqual(["understand:now", "check:todo", "answer:todo"]);
    expect(at("writing")).toEqual(["understand:done", "check:now", "answer:todo"]);
    expect(at("checking", { phase: "paused" })).toEqual(["understand:done", "check:paused", "answer:todo"]);
    expect(at("done", { phase: "succeeded", text: "Hi" })).toEqual([
      "understand:done",
      "check:done",
      "answer:done",
    ]);
    // Nothing could check it: no step says that it was.
    expect(at("unavailable", { text: "Hi" })).toEqual(["understand:done", "answer:now"]);
    const steps = [{ id: "a", kind: "tool", tool: "web_search", status: "running" }];
    expect(at("writing", { steps })).toEqual(["understand:done", "a:now", "check:todo", "answer:todo"]);
    const plan = [{ title: "Read", status: "done" as const }];
    expect(at("correcting", { plan })).toEqual([
      "understand:done",
      "plan-0:done",
      "check:now",
      "answer:todo",
    ]);
  });
});
