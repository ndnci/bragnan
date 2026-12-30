import { expect, it } from "vitest";
import limits from "../../../contracts/limits.json";
import { MOST_TURNS, goesOn, isOver, lastRun, stateOf, whyOf } from "./goals";

it("says that a goal needs the person while its turn waits for them", () => {
  expect(stateOf({ state: "working", run_status: "waiting_user" })).toBe("asking");
  expect(stateOf({ state: "working", run_status: "running" })).toBe("working");
  expect(stateOf({ state: "paused", run_status: "waiting_user" })).toBe("paused");
});

it("follows a goal only while it goes on by itself", () => {
  expect(["waiting", "working", "checking"].every((state) => goesOn({ state } as never))).toBe(true);
  expect(["paused", "reached", "stopped"].some((state) => goesOn({ state } as never))).toBe(false);
  expect(isOver({ state: "reached" }) && isOver({ state: "stopped" })).toBe(true);
});

it("has words only for the reasons it knows, and none once it is over", () => {
  expect(whyOf({ state: "paused", reason: "unchecked" })).toBe("unchecked");
  expect(whyOf({ state: "paused", reason: "something_new" })).toBeUndefined();
  expect(whyOf({ state: "reached", reason: "you" })).toBeUndefined();
});

it("finds the last turn whose request is still there", () => {
  const turn = (n: number, run_id: string | null) => ({ turn: n, run_id, verdict: null, note: null });
  expect(lastRun({ done: [turn(1, "a"), turn(2, "b"), turn(3, null)] })).toBe("b");
  expect(lastRun({ done: [] })).toBeUndefined();
});

it("gives as many turns as the server", () => {
  expect(MOST_TURNS).toBe(limits.goalTurnsMost.value);
});
