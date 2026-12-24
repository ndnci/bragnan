import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { FIELD_NEEDS, kindOf, LIMIT_GROUPS, tooMuch } from "./sandboxLimits";

const root = join(__dirname, "../../../..");
const units = JSON.parse(readFileSync(join(root, "packages/i18n/messages/en.json"), "utf8")).options.units;
const core = readFileSync(join(root, "crates/core/src/sandbox_limits.rs"), "utf8");

describe("the limits of the sandbox", () => {
  it("are all on the screen, with their words", () => {
    const keys = [...core.matchAll(/(?:whole|processors)\(\s*"(\w+)"/g)].map((m) => m[1]!);
    expect(keys.length).toBeGreaterThan(10);
    const shown = LIMIT_GROUPS.flatMap((g) => Object.keys(units[g.unit]));
    for (const key of keys) {
      expect(shown, key).toContain(key);
      expect(shown, key).toContain(`${key}Hint`);
    }
    expect(Object.keys(FIELD_NEEDS).filter((k) => !keys.includes(k))).toEqual([]);
  });

  it("are typed as what they are", () => {
    expect(["runs", "run_memory_mb", "workshop_cpus"].map(kindOf)).toEqual(["count", "memory", "processors"]);
  });

  it("warn when all of it together is more than the server has", () => {
    const recommended = { runs: 2, run_memory_mb: 512, workshops: 2, workshop_memory_mb: 1966 };
    expect(tooMuch(recommended, recommended, 7864)).toEqual([]);
    // Both are named: either one can be lowered.
    expect(tooMuch({ ...recommended, workshops: 4, workshop_memory_mb: 4096 }, recommended, 7864)).toEqual([
      "workshops",
      "workshop_memory_mb",
    ]);
    // More of them, each smaller: it fits.
    expect(tooMuch({ ...recommended, workshops: 5, workshop_memory_mb: 1024 }, recommended, 7864)).toEqual(
      [],
    );
    expect(tooMuch({ ...recommended, browser_memory_mb: 7000 }, recommended, 7864)).toEqual([
      "browser_memory_mb",
    ]);
  });

  it("never warn about what is recommended, even on a very small server", () => {
    const small = { runs: 1, run_memory_mb: 512, workshops: 1, workshop_memory_mb: 512 };
    expect(tooMuch(small, small, 512)).toEqual([]);
  });
});
