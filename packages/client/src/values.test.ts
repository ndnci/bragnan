import { expect, test } from "vitest";
import {
  blankNames,
  countedAs,
  fillMarkdown,
  fillNames,
  followed,
  namesIn,
  recount,
  scopeOf,
  slides,
  within,
  writeValue,
  type Sourced,
  type Worth,
} from "./values";

const words = { locale: "en", yes: "Yes", no: "No" };
const value = (name: string, kind: string, worth: unknown, shape = {}): Worth => ({
  name,
  kind,
  value: worth,
  shape,
});
const all = [
  value("guests", "number", 4, { unit: "people" }),
  value("price", "number", 1200.5, { unit: "EUR" }),
  value("start", "date", "2027-05-01"),
  value("outside", "switch", true),
  value("hall", "place", { name: "Town hall", lat: 1, lon: 2 }),
  value("stops", "places", [
    { name: "Station", lat: 1, lon: 2 },
    { name: "Museum", lat: 1, lon: 3 },
  ]),
  value("menu", "text", "*fish*\nor soup"),
  value("nothing", "number", null),
];

test("a text says what its data is worth", () => {
  expect(fillNames("For {{guests}} from {{ start }}, {{nothing}}, {{unknown}}, {{/a/b}}", all, words)).toBe(
    "For 4\u00a0people from May 1, 2027, –, {{unknown}}, {{/a/b}}",
  );
  expect(fillNames("{{hall}}, {{stops}}, {{outside}}, {{price}}", all, words)).toBe(
    "Town hall, Station and Museum, Yes, €1,200.50",
  );
  expect(blankNames("For {{guests}} people")).toBe("For … people");
  expect(namesIn("{{guests}} {{start}} {{guests}} {{Not One}}")).toEqual(["guests", "start"]);
});

test("a value typed by somebody never draws anything in a note", () => {
  expect(fillMarkdown("Menu: {{menu}}", all, words)).toBe("Menu: \\*fish\\* or soup");
});

test("what is worth nothing says so", () => {
  expect(writeValue(value("a", "date", "2027-02-31x"), words)).toBeNull();
  expect(writeValue(value("a", "text", ""), words)).toBeNull();
  expect(writeValue(value("a", "places", []), words)).toBeNull();
});

test("the formulas of an answer find what it follows, a date as a number of days", () => {
  expect(scopeOf(all, ["guests", "outside", "stops", "hall", "nothing"])).toEqual({
    guests: 4,
    outside: 1,
    stops: 2,
  });
  const end = countedAs(value("end", "date", "2027-05-08"));
  expect(end! - countedAs(all[2]!)!).toBe(7);
});

test("what is worked out moves with what was just typed", () => {
  const made = (name: string, kind: string, formula: string): Sourced => ({
    ...value(name, kind, 0),
    source: { from: "formula", formula },
  });
  const values: Sourced[] = [
    made("each", "number", "total / guests"),
    made("total", "number", "guests * 30 + 60"),
    made("end", "date", "start + 7"),
    made("full", "switch", "guests >= 4"),
    { ...made("rows", "number", ""), value: 9, source: { from: "table" } },
    made("lost", "number", "gone * 2"),
    ...all,
  ];
  const now = Object.fromEntries(recount(values, "2027-04-01").map((v) => [v.name, v.value]));
  expect(now).toMatchObject({ total: 180, each: 45, end: "2027-05-08", full: true, rows: 9, lost: 0 });
});

test("a table is filtered by what its values are worth, or not shown", () => {
  expect(followed([{ field: "day", value: "start" }], all)).toEqual([
    { field: "day", op: "is", value: "2027-05-01" },
  ]);
  expect(followed(undefined, all)).toEqual([]);
  expect(followed([{ field: "day", value: "nothing" }], all)).toBeNull();
  expect(followed([{ field: "day", value: "unknown" }], all)).toBeNull();
});

test("a number stays between its limits, on a slider when it can stop on each step", () => {
  expect(within(9, { min: 1, max: 8 })).toBe(8);
  expect(within(-2, {})).toBe(-2);
  expect(slides({ min: 1, max: 12 })).toBe(true);
  expect(slides({ min: 1, max: 5000 })).toBe(false);
  expect(slides({ min: 1 })).toBe(false);
});
