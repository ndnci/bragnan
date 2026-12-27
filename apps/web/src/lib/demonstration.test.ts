import { describe, expect, it } from "vitest";
import { clock, differs, pairs, thin, told } from "./demonstration";

const at = (...seconds: number[]) => seconds.map((s) => ({ at: s }));

describe("a demonstration", () => {
  it("keeps the moments that are far from the others", () => {
    expect(thin(at(0, 1, 2, 10, 20, 21, 30), 4)).toEqual(at(0, 10, 20, 30));
    expect(thin(at(0, 1, 2), 5)).toEqual(at(0, 1, 2));
    // The first and the last are how it begins and how it ends.
    expect(thin(at(0, 1, 2, 3), 2)).toEqual(at(0, 3));
  });

  it("sees a line that is written, and not a pointer that moves", () => {
    const blank = () => new Uint8ClampedArray(96 * 96 * 4).fill(255);
    const marked = (places: number) => {
      const p = blank();
      for (let i = 0; i < places; i++) p[i * 4] = p[i * 4 + 1] = p[i * 4 + 2] = 0;
      return p;
    };
    expect(differs(null, blank())).toBe(true);
    expect(differs(blank(), blank())).toBe(false);
    expect(differs(blank(), marked(6))).toBe(false);
    expect(differs(blank(), marked(20))).toBe(true);
  });

  it("writes what was said in its order, with when", () => {
    expect(clock(65)).toBe("1:05");
    expect(
      told([
        { at: 20, text: " Then I save. " },
        { at: 0, text: "I open it." },
        { at: 40, text: " " },
      ]),
    ).toBe("0:00 I open it.\n0:20 Then I save.");
  });

  it("puts two moments on a sheet", () => {
    expect(pairs([1, 2, 3])).toEqual([[1, 2], [3]]);
    expect(pairs([])).toEqual([]);
  });
});
