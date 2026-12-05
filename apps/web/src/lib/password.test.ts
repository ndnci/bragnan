import { describe, expect, it } from "vitest";
import { generatePassword } from "./password";

describe("password generator", () => {
  it("has the requested length and every character class", () => {
    for (let i = 0; i < 50; i++) {
      const p = generatePassword(16);
      expect(p).toHaveLength(16);
      expect(p).toMatch(/[a-z]/);
      expect(p).toMatch(/[A-Z]/);
      expect(p).toMatch(/[2-9]/);
      expect(p).toMatch(/[!#$%&*+\-=?@_]/);
      expect(p).not.toMatch(/[lIO01]/);
    }
  });

  it("can leave symbols out and never goes below one of each class", () => {
    expect(generatePassword(12, false)).toMatch(/^[A-Za-z2-9]{12}$/);
    expect(generatePassword(2)).toHaveLength(4);
  });

  it("rejects biased draws", () => {
    // The first draw is above the unbiased limit for every set and must be redrawn.
    let calls = 0;
    const random = (b: Uint32Array) => {
      b[0] = calls++ === 0 ? 0xffff_ffff : 5;
      return b;
    };
    expect(generatePassword(4, false, random)).toHaveLength(4);
    expect(calls).toBeGreaterThan(4);
  });
});
