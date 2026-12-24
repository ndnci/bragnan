import { readFileSync } from "node:fs";
import { join } from "node:path";
import { MODEL_FAILURES } from "@bragnan/client/modelTrouble";
import { expect, it } from "vitest";

it("every failure of a provider has its sentence", () => {
  const rust = readFileSync(join(__dirname, "../../../../crates/providers/src/lib.rs"), "utf8");
  const codes = [...rust.matchAll(/ErrorKind::\w+ => "provider_(\w+)"/g)].map((m) => m[1]);
  expect(codes.length).toBeGreaterThan(10);
  expect([...codes].sort()).toEqual([...MODEL_FAILURES].sort());
});
