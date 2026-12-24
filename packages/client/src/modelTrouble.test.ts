import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";
import { MODEL_FAILURES, modelFailure, originalError, picturesUnseen } from "./modelTrouble";

it("every failure of a provider has its sentence", () => {
  const rust = readFileSync(join(__dirname, "../../../crates/providers/src/lib.rs"), "utf8");
  const codes = [...rust.matchAll(/ErrorKind::\w+ => "provider_(\w+)"/g)].map((m) => m[1]);
  expect(codes.length).toBeGreaterThan(10);
  expect([...codes].sort()).toEqual([...MODEL_FAILURES].sort());
});

it("tells a failure of the model from the others", () => {
  expect(modelFailure("provider_quota_exceeded")).toBe("quota_exceeded");
  expect(modelFailure("worker_lost")).toBeNull();
  expect(modelFailure(null)).toBeNull();
});

it("lays out the words of a provider, and never loses them", () => {
  const said = 'HTTP 404: {"error":{"message":"No endpoints found that support image input","code":404}}';
  expect(originalError(said)).toBe(
    'HTTP 404:\n{\n  "error": {\n    "message": "No endpoints found that support image input",\n    "code": 404\n  }\n}',
  );
  expect(originalError('HTTP 500: {"error":{"mess')).toBe('HTTP 500: {"error":{"mess');
  expect(originalError("timed out")).toBe("timed out");
});

it("reads which pictures were left out, and by which models they can be read", () => {
  const offer = { provider_id: "p1", provider_label: "OpenRouter", model: "seeing-1" };
  const seen = picturesUnseen({
    model: "text-1",
    provider: "OpenRouter",
    blind: true,
    error: null,
    offers: [offer, {}],
  });
  expect(seen).toEqual({
    model: "text-1",
    provider: "OpenRouter",
    blind: true,
    error: null,
    offers: [offer],
  });
  expect(picturesUnseen({}).offers).toEqual([]);
});
