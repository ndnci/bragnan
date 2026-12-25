import { expect, it } from "vitest";
import { modelFailure, originalError, picturesUnseen, providerSaid, shortModel } from "./modelTrouble";

it("tells a failure of the model from the others", () => {
  expect(modelFailure("provider_quota_exceeded")).toBe("quota_exceeded");
  expect(modelFailure("worker_lost")).toBeNull();
  expect(modelFailure(null)).toBeNull();
  expect(modelFailure("empty_response")).toBe("empty_response");
  expect(providerSaid("empty_response")).toBe(false);
  expect(providerSaid("unavailable")).toBe(true);
});

it("lays out the words of a provider, and never loses them", () => {
  const said = 'HTTP 404: {"error":{"message":"No endpoints found that support image input","code":404}}';
  expect(originalError(said)).toBe(
    'HTTP 404:\n{\n  "error": {\n    "message": "No endpoints found that support image input",\n    "code": 404\n  }\n}',
  );
  expect(originalError('HTTP 500: {"error":{"mess')).toBe('HTTP 500: {"error":{"mess');
  expect(originalError("timed out")).toBe("timed out");
});

it("says a model without its maker", () => {
  expect(shortModel("deepseek/deepseek-v4.1-flash")).toBe("deepseek-v4.1-flash");
  expect(shortModel("mistral-large")).toBe("mistral-large");
  expect(shortModel("odd/")).toBe("odd/");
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
