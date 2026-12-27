import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { PRELOADED } from "./record";

describe("the recording of the demo", () => {
  // What comes with the page is never asked for by the browser: the recording would miss it.
  it("reads everything the server gives with the first page", () => {
    const server = readFileSync(join(process.cwd(), "src/lib/server.ts"), "utf8");
    const reads = [...server.matchAll(/\bget\("(\/api\/[^"]+)"/g)].map((m) => m[1]!);
    expect(reads.length).toBeGreaterThan(3);
    expect([...PRELOADED].sort()).toEqual([...new Set(reads)].sort());
  });
});
