import { describe, expect, it } from "vitest";
import { chartTable, heatOf, mix, partsOf, seriesOf, type Series } from "./chart";
import {
  axisNumbers,
  every,
  funnel,
  plotBars,
  plotLines,
  plotPoints,
  onTwoLines,
  radar,
  slices,
  sparkline,
  ticks,
} from "./plot";
import { arranged, nextSort, sumOf, toCsv, worthOf } from "./table";
import { framed, shades, WORLD } from "./map";
import type { ChartView } from "./views";

const box = { left: 40, top: 10, right: 340, bottom: 210 };
const series = (...values: (number | null)[][]): Series[] =>
  values.map((v, i) => ({ name: `s${i}`, points: v.map((y, x) => [x, y]) }));
const drawable = (path: string) => expect(path).not.toMatch(/NaN|Infinity|undefined/);

describe("the numbers along an axis", () => {
  it("are round and hold everything", () => {
    expect(ticks(0, 97)).toEqual([0, 25, 50, 75, 100]);
    expect(ticks(0, 0.3)).toEqual([0, 0.1, 0.2, 0.3]);
    expect(ticks(-12, 30)[0]).toBeLessThanOrEqual(-12);
    expect(ticks(5, 5)).toEqual([0, 2, 4, 6].slice(0, ticks(5, 5).length));
    expect(ticks(0, 0)).toContain(1);
    // Two rows and a half do not exist.
    expect(ticks(0, 2)).toEqual([0, 0.5, 1, 1.5, 2]);
    expect(ticks(0, 2, 4, true)).toEqual([0, 1, 2]);
    expect(ticks(0, 10, 4, true)).toEqual([0, 5, 10]);
    expect(ticks(0, 97, 4, true)).toEqual([0, 25, 50, 75, 100]);
  });

  it("are short, unless that makes two of them the same", () => {
    const say = (marks: number[]) => marks.map(axisNumbers(marks, "en"));
    expect(say([0, 1000, 2000])).toEqual(["0", "1K", "2K"]);
    expect(say([1000, 1025, 1050])).toEqual(["1K", "1.03K", "1.05K"]);
    expect(new Set(say([100001, 100002, 100003])).size).toBe(3);
  });

  it("leave out the names that would touch", () => {
    expect(every(["Mon", "Tue"], 60)).toBe(1);
    expect(every(["January", "February"], 20)).toBeGreaterThan(2);
  });
});

describe("a chart on the phone", () => {
  it("leaves a gap where a value is missing", () => {
    const { lines, across, marks } = plotLines(series([1, 2, null, 4, 5]), true, box);
    expect(lines[0]!.path.match(/M/g)).toHaveLength(2);
    expect(lines[0]!.dots[2]).toBeNull();
    expect([across[0], across.at(-1)]).toEqual([40, 340]);
    expect(marks[0]).toEqual({ value: 0, y: 210 });
    drawable(lines[0]!.path + lines[0]!.area);
  });

  it("draws one value, only missing ones, and ones that are all the same", () => {
    for (const values of [[3], [null, null], [2, 2, 2], [-4, -1]])
      for (const area of [true, false])
        for (const line of plotLines(series(values), area, box).lines) drawable(line.path + line.area);
  });

  it("stands bars on zero, below it when negative, and one on the other when stacked", () => {
    const side = plotBars(series([3, -3], [1, 2]), { stacked: false, lying: false }, box);
    const zero = side.marks.find((m) => m.value === 0)!.at;
    const [up, , down] = side.bars;
    expect(up!.y + up!.height).toBeCloseTo(zero);
    expect(side.bars.find((b) => b.series === 0 && b.at === 1)!.y).toBeCloseTo(zero);
    expect(down).toBeDefined();
    const stack = plotBars(series([3], [1]), { stacked: true, lying: false }, box);
    expect(stack.bars[0]!.x).toBe(stack.bars[1]!.x);
    expect(stack.bars[1]!.y).toBeLessThan(stack.bars[0]!.y);
    const lying = plotBars(series([3, 1]), { stacked: false, lying: true }, box);
    expect(lying.bars[0]!.width).toBeGreaterThan(lying.bars[1]!.width * 2);
  });

  it("stays on its surface, whatever its kind", () => {
    const { dots } = plotPoints(series([1, 8, 3]), box);
    for (const d of dots) {
      expect(d.x).toBeGreaterThanOrEqual(box.left);
      expect(d.y).toBeGreaterThanOrEqual(box.top);
    }
    const web = radar(series([1, 2, 3], [3, 2, 1]), 80, [100, 100]);
    [...slices([1, 0, 3], 90, 60), ...slices([1], 90), ...slices([0], 90)].forEach(drawable);
    [...web.rings, ...web.shapes, ...funnel([9, 4, 0], 200, 120), sparkline([1], 80, 30)].forEach(drawable);
  });
});

describe("a chart read", () => {
  const chart: ChartView = {
    type: "bar",
    labels: ["Rent", "Food", "Fun", "Bus", "Gym", "Phone", "Gifts", "Books", "Water"],
    series: [{ values: [9, 8, 7, 6, 5, 4, 3, 2, "= 1 + more"] }],
  };
  const words = { series: (n: number) => `Series ${n}`, value: "Value" };

  it("puts what has no colour left together", () => {
    const parts = partsOf(chart, seriesOf(chart, { more: 0 }, words), "Others");
    expect(parts).toHaveLength(8);
    expect(parts.at(-1)).toEqual({ name: "Others", value: 3 });
  });

  it("is a table of the same numbers", () => {
    const table = chartTable(chart, seriesOf(chart, { more: 4 }, words), { seriesName: "Series" });
    expect(table.columns.map((c) => c.label)).toEqual(["", "Value"]);
    expect(table.rows.at(-1)).toEqual(["Water", 5]);
  });

  it("shades a heat map from pale to strong, and all alike when they are", () => {
    const shade = heatOf(series([0, 10]));
    expect([shade(0), shade(10)].map((n) => n.toFixed(1))).toEqual(["0.1", "0.7"]);
    expect(heatOf(series([4, 4]))(4)).toBeCloseTo(0.7);
    expect(mix("#ffffff", "#000000", 0.5)).toBe("#808080");
  });
});

describe("the rows of a table", () => {
  const view = {
    columns: [{ label: "City" }, { label: "Cost", type: "number" as const }],
    rows: [
      ["São Paulo", "= n * 10"],
      ["Oslo", 90],
      ["Rome", null],
    ],
  };
  const worth = worthOf(view, { n: 2 });

  it("are found without accents, sorted with the empty ones last, and added up", () => {
    expect(arranged(worth, "sao", null, "en").map((r) => r[0])).toEqual(["São Paulo"]);
    expect(arranged(worth, "", { by: 1, down: true }, "en").map((r) => r[1])).toEqual([90, 20, null]);
    expect(arranged(worth, "", { by: 1, down: false }, "en").map((r) => r[1])).toEqual([20, 90, null]);
    expect(sumOf(worth, 1)).toBe(110);
    expect([null, { by: 1, down: false }, { by: 1, down: true }].map((s) => nextSort(s, 1)?.down)).toEqual([
      false,
      true,
      undefined,
    ]);
  });

  it("leave for a spreadsheet as text it does not run", () => {
    expect(toCsv([["=cmd()", 'a "b"', -2, null]])).toBe(`'=cmd(),"a ""b""",-2,\r\n`);
  });
});

describe("the part of the world a map shows", () => {
  it("is around its places, inside the world and never too close", () => {
    const [x, y, w, h] = framed([{ lat: 48.85, lng: 2.35 }], [], null);
    expect(w).toBe(130);
    expect(x >= 0 && y >= 0 && x + w <= WORLD.width && y + h <= WORLD.height).toBe(true);
    expect(framed([], [], null)).toEqual([0, 0, WORLD.width, WORLD.height]);
  });

  it("is darker where there is more", () => {
    const shade = shades([{ value: 1 }, { value: 5 }]);
    expect(shade(5)).toBeGreaterThan(shade(1));
    expect(shade(undefined)).toBe(0.7);
  });
});

describe("the names around a radar", () => {
  it("are on two lines at most, and never longer than their place", () => {
    expect(onTwoLines("Old Town Inc")).toEqual(["Old Town Inc"]);
    expect(onTwoLines("Zinc and Company")).toEqual(["Zinc and", "Company"]);
    expect(onTwoLines("Riverside Nursery")).toEqual(["Riverside", "Nursery"]);
    expect(onTwoLines("The long name of a company")).toEqual(["The long", "name of a c…"]);
    expect(onTwoLines("Straightforward")[0]).toHaveLength(12);
    expect(onTwoLines("")).toEqual([""]);
  });
});
