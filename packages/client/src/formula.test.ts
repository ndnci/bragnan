import { describe, expect, it } from "vitest";
import formulas from "../../../contracts/answer-formulas.json";
import { compile, FormulaError, valueOf } from "./formula";

describe("the calculator of an answer", () => {
  it.each(formulas.cases as [string, Record<string, number>, number | null][])(
    "%s with %o is %s",
    (formula, scope, worth) => {
      const value = valueOf(formula, scope);
      if (worth === null) expect(value).toBeNull();
      else expect(value).toBeCloseTo(worth, 9);
    },
  );

  it("takes numbers as they are, and nothing else", () => {
    expect(valueOf(12, {})).toBe(12);
    for (const other of [null, undefined, true, Infinity, {}, []]) expect(valueOf(other, {})).toBeNull();
  });

  it("refuses what would take long to read", () => {
    expect(() => compile("(".repeat(60) + "1" + ")".repeat(60))).toThrow(FormulaError);
    expect(() => compile("-".repeat(100) + "1")).toThrow(FormulaError);
    expect(() => compile("1+".repeat(400) + "1")).toThrow(FormulaError);
  });
});
