import { expect, test } from "vitest";
import cases from "../../../contracts/turns.json";
import type { TileConfig } from "./pages";
import { monthsLater, turnInForm, turnNow, turnsReady, type Turn } from "./turns";

const config = (c: { people: string[]; every: string; each: number; turn: Turn }): TileConfig => ({
  text: "The bins",
  items: c.people.map((id) => ({ id, text: id.toUpperCase() })),
  every: c.every,
  each: c.each,
  turn: c.turn,
});

test.each(cases.states)("$says", (c) => {
  const now = turnNow(config(c), c.today)!;
  expect(now.who.id).toBe(c.who);
  expect([now.since, now.until]).toEqual([c.since, c.until]);
  expect(now.then.map((t) => t.who.id)).toEqual(c.then);
  expect(now.ahead).toBe(c.since !== null && c.since > c.today);
});

test("what a press leaves is what is then shown", () => {
  // The server makes the change: here, what it leaves is read.
  const after = (says: string) => cases.acts.find((a) => a.says.startsWith(says))!;
  const skip = after("passing: ");
  expect(turnNow(config({ ...skip, turn: skip.after }), skip.today)).toMatchObject({
    who: { id: "c" },
    since: "2027-01-11",
  });
  const swap = after("exchanging: ");
  const now = turnNow(config({ ...swap, turn: swap.after }), swap.today)!;
  expect(now.who.id).toBe("c");
  expect(now.then).toEqual([
    { who: { id: "b", text: "B" }, day: "2027-01-11" },
    { who: { id: "a", text: "A" }, day: "2027-01-18" },
  ]);
});

test("the last day of a month is the last day of a shorter one", () => {
  expect(monthsLater("2027-10-31", 4)).toBe("2028-02-29");
  expect(monthsLater("2027-12-15", 1)).toBe("2028-01-15");
});

test("it needs something to do, two people and a day", () => {
  const ready = config(cases.states[0]!);
  expect(turnsReady(ready)).toBe(true);
  expect(turnsReady({ ...ready, text: " " })).toBe(false);
  expect(turnsReady({ ...ready, items: ready.items!.slice(0, 1) })).toBe(false);
  expect(turnNow({ ...ready, items: [] }, "2027-01-04")).toBeNull();
});

test("in a form, the turn stays with the same person until somebody says otherwise", () => {
  const was = config({
    people: ["a", "b", "c"],
    every: "week",
    each: 1,
    turn: { from: "2027-01-04", first: "a" },
  });
  // The second week: it is the turn of b, since the 11th.
  expect(turnInForm(was, was, "2027-01-12")).toMatchObject({ who: { id: "b" }, since: "2027-01-11" });
  const without = { ...was, items: was.items!.filter((p) => p.id !== "a"), every: "day" };
  expect(turnInForm(without, was, "2027-01-12")).toMatchObject({ who: { id: "b" }, since: "2027-01-11" });
  // The one whose turn it is is taken out: the one after has it.
  const gone = { ...was, items: was.items!.filter((p) => p.id !== "b") };
  expect(turnInForm(gone, was, "2027-01-12").who?.id).toBe("c");
  // Somebody said otherwise.
  const said = { ...was, turn: { from: "2027-01-12", first: "c" } };
  expect(turnInForm(said, was, "2027-01-12")).toMatchObject({ who: { id: "c" }, since: "2027-01-12" });
  // A new one: the first, from today.
  expect(turnInForm({ items: [{ text: "Nora" }, { text: "Elias" }] }, {}, "2027-01-12")).toEqual({
    who: { text: "Nora" },
    since: "2027-01-12",
  });
});
