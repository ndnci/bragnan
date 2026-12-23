import { describe, expect, it } from "vitest";
import { modelSuggestions } from "./modelChoice";

describe("modelSuggestions", () => {
  it("groups the models by provider and suggests each name once", () => {
    const groups = modelSuggestions(
      [
        {
          label: "Team",
          kind: "openai",
          default_model: "gpt-mini",
          models: [{ id: "gpt-big" }, { id: "gpt-mini" }, { id: "gpt-image", uses: ["image"] }],
        },
        { label: "Router", kind: "openrouter", models: [{ id: "gpt-big" }, { id: "anthropic/claude" }] },
        { label: "Empty", kind: "mistral", models: [] },
      ],
      (p) => `${p.label} (${p.kind})`,
    );
    expect(groups.map((g) => ({ ...g, items: g.items.map((o) => o.value) }))).toEqual([
      { group: "Team (openai)", items: ["gpt-big", "gpt-mini"] },
      { group: "Router (openrouter)", items: ["anthropic/claude"] },
    ]);
  });
});
