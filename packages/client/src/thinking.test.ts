import { expect, test } from "vitest";
import { offersThinking, thinkingOff, type ThinkingChoice } from "./thinking";

const model = (name: string) => ({ provider_id: "p", provider_label: "Service", model: name });
const choice: ThinkingChoice = {
  models: [
    { ...model("both"), thinking: { quick: true, deep: true } },
    { ...model("always"), thinking: { quick: false, deep: true } },
    { ...model("full"), thinking: { quick: true, deep: false } },
    { ...model("plain"), thinking: { quick: false, deep: false } },
    { ...model("unsaid"), thinking: null },
  ],
  kept: null,
  thinking: { allowed: true, usual: { quick: true, deep: true } },
};

test("the model that would answer decides what can be chosen", () => {
  expect(thinkingOff(choice, null)).toBeNull();
  expect(thinkingOff(choice, model("both"), "deep")).toBeNull();
  expect(thinkingOff(choice, model("always"))).toBeNull();
  expect(thinkingOff(choice, model("always"), "quick")).toBe("least");
  expect(thinkingOff(choice, model("full"), "deep")).toBe("most");
  expect(thinkingOff(choice, model("plain"), "deep")).toBe("fixed");
  expect(thinkingOff(choice, model("unsaid"))).toBe("unknown");
});

test("the model kept for every message counts, unless it cannot be used here", () => {
  const kept = { ...model("plain"), refused_here_only: false };
  expect(thinkingOff({ ...choice, kept }, null)).toBe("fixed");
  expect(thinkingOff({ ...choice, kept }, model("both"))).toBeNull();
  expect(thinkingOff({ ...choice, kept: { ...kept, refused: "model_not_allowed" } }, null)).toBeNull();
});

test("nothing is offered before it is known, when it is turned off, or by an older instance", () => {
  expect(thinkingOff(undefined, null)).toBe("loading");
  expect(thinkingOff({ ...choice, thinking: { allowed: false } }, null)).toBe("instance");
  expect(offersThinking(undefined)).toBe(true);
  expect(offersThinking(choice)).toBe(true);
  expect(offersThinking({ models: [] })).toBe(false);
});
