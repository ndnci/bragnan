import { describe, expect, it } from "vitest";
import { chosenField, lacks, partFields, withoutGaps } from "./tableLooks";
import type { Field, FieldKind } from "./tables";

const field = (key: string, kind: FieldKind) => ({ id: key, key, name: key, kind, options: {} }) as Field;

describe("the looks of a table", () => {
  const fields = [field("name", "text"), field("paid", "checkbox"), field("stage", "choice")];

  it("take the first column that suits when the one of the view is gone", () => {
    expect(chosenField(partFields(fields), "stage")?.key).toBe("stage");
    expect(chosenField(partFields(fields), "deleted")?.key).toBe("stage");
    expect(chosenField([], "stage")).toBeUndefined();
  });

  it("say which column they lack", () => {
    expect(lacks("grid", [])).toBeNull();
    expect(lacks("columns", fields)).toBeNull();
    expect(lacks("columns", [field("name", "text")])).toBe("choice");
    expect(lacks("calendar", fields)).toBe("date");
    expect(lacks("chart", [field("price", "money")])).toBe("part");
  });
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
