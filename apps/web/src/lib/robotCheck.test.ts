import { createHash } from "node:crypto";
import { describe, expect, it } from "vitest";
import { hasher, solve } from "./robotCheck";

const hex = (h: Uint32Array) => [...h].map((w) => w.toString(16).padStart(8, "0")).join("");
const real = (s: string) => createHash("sha256").update(s).digest("hex");

describe("the calculation of the check against robots", () => {
  it("hashes as the standard does, whatever the length", () => {
    for (let n = 0; n < 200; n++) {
      const start = "a".repeat(n);
      const hash = hasher(start);
      for (const end of ["", "1", "é", "123456789", "z".repeat(70)])
        expect(hex(hash(end)), `${n} and ${end.length}`).toBe(real(start + end));
    }
  });

  it("finds a number the server accepts", async () => {
    const puzzle = "1800000000.12.0123456789abcdef0123456789abcdef.00112233445566778899aabbccddeeff";
    const answer = await solve(puzzle);
    expect(answer?.startsWith(`${puzzle}.`)).toBe(true);
    expect(real(answer!).startsWith("000")).toBe(true);
  });

  it("stops when the page no longer needs it", async () => {
    const stop = new AbortController();
    const work = solve("1800000000.60.00.00", stop.signal);
    stop.abort();
    expect(await work).toBeNull();
  });
});
