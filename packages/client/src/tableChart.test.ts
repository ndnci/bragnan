import { describe, expect, it } from "vitest";
import { chartAsked, chartOf, withoutGaps, type ChartLooks } from "./tableChart";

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
  part: (_: unknown, __: unknown, value: string | null) => value ?? "none",
};
const drawn = (looks: ChartLooks, groups: Parameters<typeof chartOf>[2]) =>
  chartOf(FIELDS, looks, groups, words);

it("without a choice, a chart counts the rows by the first column that suits", () => {
  expect(chartAsked({}, FIELDS)).toEqual({ group_by: "state", period: "month", measures: [] });
  // The columns it names may be gone since.
  const gone: ChartLooks = { group_by: "old", measure: { field: "old", measure: "sum" } };
  expect(chartAsked(gone, FIELDS)).toEqual({ group_by: "state", period: "month", measures: [] });
  expect(chartAsked({}, [FIELDS[2]!]).group_by).toBeUndefined();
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
