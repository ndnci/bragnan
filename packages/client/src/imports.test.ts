import { expect, test } from "vitest";
import { advisedWay, betterOf, pick, pickedIds, pickOnly, waitingOf, type Better } from "./imports";

const proposal = (id: string, more: Partial<Better> = {}): Better => ({
  id,
  place: "tables",
  title: `Tables ${id}`,
  instead_of: "Notion",
  what: "Bragnan keeps them here.",
  note: null,
  advised: true,
  state: "proposed",
  outcome: null,
  ...more,
});

test("what Bragnan advises is ticked, until the person says otherwise", () => {
  const all = [proposal("a"), proposal("b", { advised: false }), proposal("c")];
  expect(pickedIds(all, {})).toEqual(["a", "c"]);
  const picks = pick(pick({}, all[0]!, false), all[1]!, true);
  expect(pickedIds(all, picks)).toEqual(["b", "c"]);
  // Another proposal under the same name is not the one that was answered.
  expect(pickedIds([proposal("a", { title: "Calendar" })], picks)).toEqual(["a"]);
});

test("one can be asked for alone, and what is done or under way no longer waits", () => {
  const all = [
    proposal("a"),
    proposal("b", { state: "not_done" }),
    proposal("c", { state: "chosen" }),
    proposal("d", { state: "done" }),
  ];
  expect(waitingOf({ proposals: all }).map((p) => p.id)).toEqual(["a", "b"]);
  // What did not work is never tried again by itself.
  expect(pickedIds(waitingOf({ proposals: all }), {})).toEqual(["a"]);
  expect(pickedIds(all, pickOnly(all, all[1]!))).toEqual(["b"]);
});

test("an instance older than the phone app proposes nothing", () => {
  expect(betterOf({})).toEqual([]);
});

test("a server is best read over SSH, a service that gives a file by its file", () => {
  expect(advisedWay(null)).toBe("ssh");
  expect(advisedWay("hermes")).toBe("ssh");
  expect(advisedWay("chatgpt")).toBe("archive");
});
