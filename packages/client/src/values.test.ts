import { describe, expect, it, test } from "vitest";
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
  nextReading,
  partsOf,
  trailOf,
  waysOf,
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

describe("data read in an API", () => {
  const read = (name: string, next_at: string | null, more: object = {}) => ({
    id: `id-${name}`,
    name,
    kind: "number",
    shape: {},
    access: "own",
    used_on: ["here"],
    source: { from: "api" },
    reading: { next_at },
    ...more,
  });

  it("says where each kind can come from", () => {
    expect(waysOf("number")).toEqual(["typed", "formula", "table", "api"]);
    expect(waysOf("text")).toEqual(["typed", "api"]);
    expect(waysOf("place")).toEqual(["typed"]);
  });

  it("reads what the page shows, the one that waits the longest first", () => {
    const late = read("late", "2027-01-01T10:00:00Z");
    const later = read("later", "2027-01-01T11:00:00Z");
    expect(nextReading([later, late], "here")).toEqual({
      id: "id-late",
      at: Date.parse("2027-01-01T10:00:00Z"),
    });
    expect(nextReading([late], "elsewhere")).toBeNull();
    // It failed too often, or belongs to somebody else.
    expect(nextReading([read("off", null)], "here")).toBeNull();
    expect(nextReading([{ ...late, access: "change" }], "here")).toBeNull();
  });

  it("reads what a formula of the page needs", () => {
    const rate = read("rate", "2027-01-01T10:00:00Z", { used_on: [] });
    const formula = (name: string, text: string, used_on: string[]) =>
      read(name, null, { used_on, source: { from: "formula", formula: text }, reading: undefined });
    const chain = [rate, formula("half", "rate / 2", []), formula("total", "round(half * 3)", ["here"])];
    expect(nextReading(chain, "here")?.id).toBe("id-rate");
    expect(nextReading(chain, "elsewhere")).toBeNull();
  });

  it("lists what an answer holds that fits, with where it is", () => {
    const answer = {
      now: { level: 3.5, "a/b": "12", open: true, at: "2027-05-01T08:00" },
      list: [{ name: "Quay" }],
      none: null,
    };
    expect(partsOf(answer, "number").map((p) => [p.pointer, p.value])).toEqual([
      ["/now/level", 3.5],
      ["/now/a~1b", "12"],
    ]);
    expect(partsOf(answer, "date").map((p) => p.pointer)).toEqual(["/now/at"]);
    expect(partsOf(answer, "text")).toHaveLength(5);
    expect(partsOf(answer, "choice", ["Quay"]).map((p) => p.trail)).toEqual([["list", "0", "name"]]);
    expect(trailOf("/now/a~1b")).toEqual(["now", "a/b"]);
    expect(partsOf(7, "number")).toEqual([{ pointer: "", trail: [], value: 7 }]);
  });
});
