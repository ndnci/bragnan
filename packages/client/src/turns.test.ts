import { expect, test } from "vitest";
import cases from "../../../contracts/turns.json";
import type { TileConfig } from "./pages";
import {
  lineOf,
  mentionAt,
  monthsLater,
  peopleIn,
  strangers,
  turnInForm,
  turnNow,
  turnsReady,
  WHOLE_PAGE,
  writtenPeople,
  type PagePeople,
  type Turn,
} from "./turns";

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

test("who takes turns is names, accounts after an @, and everyone of a group, each once", () => {
  const person = (n: number, name: string) => ({ user: `018f0000-0000-7000-8000-00000000a00${n}`, name });
  const [nora, elias, kim, other] = [
    person(1, "Nora Lind"),
    person(2, "Elias"),
    person(3, "Kim"),
    person(4, "Kim"),
  ];
  const offered: PagePeople = {
    page: [nora!, elias!],
    spaces: [{ id: "house", name: "House", people: [nora!, kim!] }],
  };
  const made = peopleIn("Gran\n@Nora Lind\n\n", [], [nora!], [WHOLE_PAGE, "house"], offered);
  expect(made).toEqual([
    { text: "Gran" },
    { id: "00000000a001", text: "Nora Lind", user: nora!.user },
    { ...lineOf(elias!), group: true },
    { ...lineOf(kim!), group: true },
  ]);
  expect(writtenPeople(made)).toBe("Gran\n@Nora Lind");
  // Opened again, the text says the same people; a group this person is not in keeps those it brought.
  expect(peopleIn(writtenPeople(made), made, [], ["elsewhere"], offered)).toEqual(made);
  expect(peopleIn("Gran\n@Nora Lind", made, [], [], offered)).toEqual(made.slice(0, 2));
  // Two people of the same name are two lines; the same person twice is one.
  const twins = peopleIn("@Kim\n@Kim\n@Kim", [], [kim!, other!], [], offered);
  expect(twins.map((p) => p.user)).toEqual([kim!.user, other!.user]);
  // A whole name typed by hand is the only account that has it; with two of them, one has to be chosen.
  expect(peopleIn("@Kim", [], [], [], offered)).toEqual([lineOf(kim!)]);
  const both = { page: [kim!], spaces: [{ id: "house", name: "House", people: [kim!, other!] }] };
  expect(strangers(peopleIn("@Kim", [], [], [], both))).toHaveLength(1);
  const nobody = peopleIn("Gran\n@Somebody", [], [], [], offered);
  expect(strangers(nobody)).toEqual([{ text: "@Somebody" }]);
  expect(turnsReady({ text: "The bins", items: nobody })).toBe(false);
  expect(turnsReady({ text: "The bins", items: [lineOf(nora!)], with: [WHOLE_PAGE] })).toBe(true);
});

test("what is typed after an @ is looked for on the line of the cursor", () => {
  expect(mentionAt("Gran\n@no", 8)).toEqual({ said: "no", from: 5, to: 8 });
  expect(mentionAt("@", 1)).toEqual({ said: "", from: 0, to: 1 });
  expect(mentionAt("@Nora Lind\nGran", 3)).toEqual({ said: "No", from: 0, to: 10 });
  expect(mentionAt("Gran\n@no", 2)).toBeNull();
  expect(mentionAt("gran@home", 9)).toBeNull();
  expect(mentionAt("", 0)).toBeNull();
});
