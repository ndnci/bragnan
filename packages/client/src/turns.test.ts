import { expect, test } from "vitest";
import cases from "../../../contracts/turns.json";
import type { TileConfig } from "./pages";
import {
  chosenIn,
  lineOf,
  looksOf,
  monthsLater,
  peopleTyped,
  soughtIn,
  turnInForm,
  turnNow,
  turnsReady,
  WHOLE_PAGE,
  withGroups,
  withMore,
  type PagePeople,
  type Turn,
} from "./turns";

const config = (c: {
  people: string[];
  gone?: string[];
  every: string;
  each: number;
  turn: Turn;
}): TileConfig => ({
  text: "The bins",
  items: c.people.map((id) => ({ id, text: id.toUpperCase(), gone: c.gone?.includes(id) })),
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
  // Somebody looked for and not found has to be chosen, or taken off.
  expect(turnsReady({ ...ready, items: [...ready.items!, { text: "@nobody" }] })).toBe(false);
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

const person = (n: number, name: string) => ({ user: `018f0000-0000-7000-8000-00000000a00${n}`, name });
const nora = person(1, "Nora Lind");
const elias = person(2, "Elias");
const kim = person(3, "Kim");
const other = person(4, "Kim");
const offered: PagePeople = {
  page: [nora, elias],
  spaces: [{ id: "house", name: "House", people: [nora, kim] }],
};

test("who takes turns is who was chosen, then everyone of the groups, each once", () => {
  const chosen = [{ text: "Gran" }, lineOf(nora)];
  const made = withGroups(chosen, [], [WHOLE_PAGE, "house"], offered);
  expect(made).toEqual([
    { text: "Gran" },
    { id: "00000000a001", text: "Nora Lind", user: nora.user },
    { ...lineOf(elias), group: true },
    { ...lineOf(kim), group: true },
  ]);
  expect(chosenIn(made)).toEqual(chosen);
  // A group this person is not in keeps those it brought; without it, they are gone.
  expect(withGroups(chosen, made, ["elsewhere"], offered)).toEqual(made);
  expect(withGroups(chosen, made, [], offered)).toEqual(chosen);
  // Two people of the same name are two; the same account twice is one.
  expect(withMore(chosen, [lineOf(kim), lineOf(other), lineOf(nora), { text: "Gran" }])).toHaveLength(5);
  expect(turnsReady({ text: "The bins", items: [lineOf(nora)], with: [WHOLE_PAGE] })).toBe(true);
  expect(turnsReady({ text: "The bins", items: [lineOf(nora)] })).toBe(false);
});

test("what is typed is names, and accounts by their whole name after an @", () => {
  expect(peopleTyped("Gran\n  Mia Berg , @nora lind;", offered)).toEqual({
    people: [{ text: "Gran" }, { text: "Mia Berg" }, lineOf(nora)],
    left: "",
  });
  expect(peopleTyped("@Somebody, Gran", offered)).toEqual({ people: [{ text: "Gran" }], left: "@Somebody" });
  // Two accounts have that name: one has to be chosen.
  const both = { page: [kim], spaces: [{ id: "house", name: "House", people: [kim, other] }] };
  expect(peopleTyped("@Kim", both).left).toBe("@Kim");
  expect(soughtIn(" @no")).toEqual({ said: "no", account: true });
  expect(soughtIn("gran@home")).toEqual({ said: "gran@home", account: false });
});

test("how somebody looks comes from wherever it is known", () => {
  const looks = looksOf([{ ...nora, avatar: { drawn: "f2" } }, kim], undefined);
  expect(looks.get(nora.user)).toEqual({ drawn: "f2" });
  expect(looks.has(kim.user)).toBe(false);
});

test("whose account is closed takes no turn, and nobody has it when nobody is left", () => {
  const items = [{ id: "a", text: "A", user: "a", gone: true }];
  const turn = { from: "2027-01-04", first: "a" };
  expect(turnNow({ items, turn }, "2027-01-04")).toBeNull();
  const two = [...items, { id: "b", text: "B" }];
  expect(turnNow({ items: two, turn }, "2027-01-04")!.who.id).toBe("b");
  expect(turnInForm({ items: two, turn }, { items: two, turn }, "2027-01-04").who!.id).toBe("b");
});
