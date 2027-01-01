import { describe, expect, it } from "vitest";
import { chartAsked, chartOf, withoutGaps, type ChartLooks, type Summary } from "./tableChart";

const field = (key: string, kind: string, options = {}) => ({ key, kind, name: key.toUpperCase(), options });
const FIELDS = [
  field("company", "text"),
  field("state", "choice"),
  field("price", "money", { currency: "EUR" }),
  field("visit", "date"),
];
const words = {
  count: "Rows",
  measured: (measure: string, name: string) => `${name} ${measure}`,
  title: (what: string, by: string) => `${what} by ${by}`,
  split: (what: string, by: string, split: string) => `${what} by ${by} and ${split}`,
  others: "Others",
  part: (_: unknown, __: unknown, value: string | null) => value ?? "none",
};
const drawn = (looks: ChartLooks, groups: Summary["groups"], more: Partial<Summary> = {}) =>
  chartOf(FIELDS, looks, { groups, ...more }, words);

it("without a choice, a chart counts the rows by the first column that suits", () => {
  expect(chartAsked({}, FIELDS)).toEqual({ group_by: "state", period: "month", measures: [] });
  // The columns it names may be gone since.
  const gone: ChartLooks = { group_by: "old", measure: { field: "old", measure: "sum" } };
  expect(chartAsked(gone, FIELDS)).toEqual({ group_by: "state", period: "month", measures: [] });
  expect(chartAsked({}, [FIELDS[2]!])).toBeUndefined();
});

it("a chart says what it measures, with its unit", () => {
  const looks: ChartLooks = { chart: "pie", measure: { field: "price", measure: "sum" } };
  expect(
    drawn(looks, [
      { value: "asked", count: 2, measures: [null] },
      { value: "accepted", count: 1, measures: [9400] },
    ]),
  ).toEqual({
    type: "pie",
    title: "PRICE sum by STATE",
    labels: ["asked", "accepted"],
    series: [{ name: "PRICE sum", values: [null, 9400] }],
    unit: "EUR",
    decimals: undefined,
  });
});

it("a month without a row is there too, except in shares", () => {
  const groups = [
    { value: "2027-01-01", count: 1, measures: [] },
    { value: "2027-03-01", count: 4, measures: [] },
  ];
  expect(drawn({ group_by: "visit" }, groups)?.series).toEqual([{ name: "Rows", values: [1, 0, 4] }]);
  expect(drawn({ group_by: "visit", chart: "pie" }, groups)?.labels).toEqual(["2027-01-01", "2027-03-01"]);
});

describe("a second column", () => {
  const groups = [
    { value: "2027-01-01", count: 3, measures: [] },
    { value: "2027-03-01", count: 1, measures: [] },
  ];
  const looks: ChartLooks = { chart: "stacked", group_by: "visit", split_by: "company" };
  const part = (value: string, split: string | null, count: number) => ({
    value,
    split,
    count,
    measures: [],
  });

  it("makes one series for each of its values, the largest first", () => {
    const parts = [
      part("2027-01-01", "North", 1),
      part("2027-01-01", "South", 2),
      part("2027-03-01", "South", 1),
    ];
    expect(chartAsked(looks, FIELDS)?.split_by).toBe("company");
    const chart = drawn(looks, groups, { parts });
    expect(chart).toMatchObject({ type: "stacked", title: "Rows by VISIT and COMPANY" });
    expect(chart?.series).toEqual([
      { name: "South", values: [2, 0, 1] },
      { name: "North", values: [1, 0, 0] },
    ]);
  });

  it("is in the order of its choices", () => {
    const fields = [FIELDS[0]!, field("state", "choice", { choices: [{ id: "asked" }, { id: "signed" }] })];
    const series = chartOf(
      fields,
      { chart: "bars", group_by: "company", split_by: "state" },
      {
        groups: [{ value: "North", count: 3, measures: [] }],
        parts: [part("North", "signed", 2), part("North", null, 1), part("North", "asked", 1)],
      },
      words,
    )?.series;
    expect(series?.map((s) => s.name)).toEqual(["asked", "signed", "none"]);
  });

  it("puts together what has no colour left, and only what can be added up", () => {
    const parts = Array.from({ length: 15 }, (_, i) => part("2027-01-01", `c${i}`, 15 - i));
    const all = drawn(looks, groups, { parts })!.series;
    expect(all).toHaveLength(12);
    expect(all.at(-1)).toEqual({ name: "Others", values: [4 + 3 + 2 + 1, 0, 0] });
    const averages = drawn(
      { ...looks, measure: { field: "price", measure: "average" } },
      groups.map((g) => ({ ...g, measures: [5] })),
      { parts: parts.map((p) => ({ ...p, measures: [5] })) },
    )!.series;
    expect(averages).toHaveLength(12);
    expect(averages.some((s) => s.name === "Others")).toBe(false);
  });

  it("waits for its parts when the rows were counted before it was chosen", () => {
    expect(drawn(looks, groups, {})).toBeNull();
    expect(drawn(looks, groups, { parts: [] })).toBeNull();
  });

  it("is left aside by shares, and when it is the first one", () => {
    expect(chartAsked({ ...looks, chart: "donut" }, FIELDS)?.split_by).toBeUndefined();
    expect(chartAsked({ ...looks, split_by: "visit" }, FIELDS)?.split_by).toBeUndefined();
  });
});

describe("a cloud of points", () => {
  const fields = [...FIELDS, field("size", "number", { unit: "m²" })];
  const looks: ChartLooks = { chart: "scatter", measure: { field: "price", measure: "sum" } };

  it("puts one column of numbers against another", () => {
    expect(chartAsked(looks, fields)).toEqual({ points: ["size", "price"], measures: [] });
    expect(chartOf(fields, looks, { groups: [], points: [[40, 900]] }, words)).toMatchObject({
      type: "scatter",
      title: "PRICE by SIZE",
      series: [{ name: "PRICE", points: [[40, 900]] }],
      unit: "EUR",
    });
  });

  it("needs two of them", () => {
    expect(chartAsked(looks, FIELDS)).toBeNull();
    expect(drawn(looks, [])).toBeNull();
  });
});

it("nothing is drawn when no row has what is measured", () => {
  expect(drawn({}, [])).toBeNull();
  expect(
    drawn({ measure: { field: "price", measure: "most" } }, [{ value: "asked", count: 3, measures: [null] }]),
  ).toBeNull();
});

describe("the periods of a chart", () => {
  it("are all there, those without a row too", () => {
    const parts = [
      { value: "2026-11-01", amount: 2 },
      { value: "2027-02-01", amount: 1 },
      { value: null, amount: 4 },
    ];
    expect(withoutGaps(parts, "month", 0)).toEqual([
      { value: "2026-11-01", amount: 2 },
      { value: "2026-12-01", amount: 0 },
      { value: "2027-01-01", amount: 0 },
      { value: "2027-02-01", amount: 1 },
      { value: null, amount: 4 },
    ]);
    expect(withoutGaps(parts, "month", null)[1]).toEqual({ value: "2026-12-01", amount: null });
  });

  it("go by weeks and by years", () => {
    const by = (from: string, to: string, period: "week" | "year") =>
      withoutGaps(
        [
          { value: from, amount: 1 },
          { value: to, amount: 1 },
        ],
        period,
        0,
      ).map((p) => p.value);
    expect(by("2026-12-21", "2027-01-04", "week")).toEqual(["2026-12-21", "2026-12-28", "2027-01-04"]);
    expect(by("2024-01-01", "2026-01-01", "year")).toEqual(["2024-01-01", "2025-01-01", "2026-01-01"]);
  });

  it("stay as they are when there would be too many, or none", () => {
    const far = [
      { value: "1950-01-01", amount: 1 },
      { value: "2026-01-01", amount: 1 },
    ];
    expect(withoutGaps(far, "day", 0)).toEqual(far);
    expect(withoutGaps([{ value: null, amount: 3 }], "day", 0)).toEqual([{ value: null, amount: 3 }]);
  });
});
