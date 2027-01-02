import { expect, test } from "vitest";
import { laneFields, laneOf, lanesOf, NO_LANE, saidOn, valueOfLane } from "./tableLanes";

const state = {
  key: "state",
  kind: "choice",
  options: {
    choices: [
      { id: "a", name: "Asked", color: "blue" },
      { id: "b", name: "Received" },
    ],
  },
};
const done = { key: "done", kind: "checkbox", options: {} };
const words = { without: "Without", yes: "Yes", no: "No" };
const row = (id: string, cells: Record<string, unknown>) => ({ id, cells });

test("a row is in the column of its choice, and in none when it is gone", () => {
  const rows = [row("1", { state: "b" }), row("2", { state: "deleted" }), row("3", { state: null })];
  const lanes = lanesOf(state, rows, words);
  expect(lanes.map((l) => [l.name, l.rows.map((r) => r.id)])).toEqual([
    ["Without", ["2", "3"]],
    ["Asked", []],
    ["Received", ["1"]],
  ]);
  expect(valueOfLane(state, NO_LANE)).toBeNull();
  expect(valueOfLane(state, "a")).toBe("a");
});

test("a choice every row must have offers no column without it", () => {
  const all = lanesOf({ ...state, required: true }, [row("1", { state: "a" })], words);
  expect(all.map((l) => l.id)).toEqual(["a", "b"]);
});

test("a box makes two columns", () => {
  expect(lanesOf(done, [row("1", {})], words).map((l) => l.rows.length)).toEqual([1, 0]);
  expect(laneOf(done, row("1", { done: true }))).toBe("true");
  expect(valueOfLane(done, "true")).toBe(true);
  expect(laneFields([done, { key: "n", kind: "number" }, state]).map((f) => f.key)).toEqual([
    "state",
    "done",
  ]);
});

test("a card says what holds something", () => {
  const fields = ["a", "b", "c", "d", "e"].map((key) => ({ key, kind: "text" }));
  const said = saidOn(fields, row("1", { a: "x", b: "", c: false, d: [], e: 0 }), ["a"]);
  expect(said.map((f) => f.key)).toEqual(["e"]);
});
