import { describe, expect, it } from "vitest";
import { goalOf, isShare, isTable, isWorking, placed } from "./training";

describe("training", () => {
  it("offers the files that can be a table", () => {
    expect(["a.csv", "B.TSV", "c.xlsx", "d.csv.zip"].filter((name) => isTable({ name }))).toEqual([
      "a.csv",
      "B.TSV",
    ]);
  });

  it("asks how much of a column of numbers, and which one of the others", () => {
    expect(goalOf({ number: true })).toBe("number");
    expect(goalOf({ number: false })).toBe("category");
    expect(goalOf(undefined)).toBe("category");
  });

  it("knows what is going on and how a measure is written", () => {
    expect(isWorking({ status: "training" })).toBe(true);
    expect(isWorking({ status: "stopped" })).toBe(false);
    expect(isShare("explained")).toBe(true);
    expect(isShare("mean_error")).toBe(false);
  });

  it("places true values and answers on one scale", () => {
    expect(
      placed([
        [0, 10],
        [5, 5],
        [null, 3],
      ]),
    ).toEqual({
      points: [
        [0, 1],
        [0.5, 0.5],
      ],
      low: 0,
      high: 10,
    });
    expect(placed([]).points).toEqual([]);
    expect(placed([[4, 4]]).points).toEqual([[0.5, 0.5]]);
  });
});
