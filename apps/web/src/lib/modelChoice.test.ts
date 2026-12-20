import { describe, expect, it } from "vitest";
import {
  activeChoice,
  currentKey,
  groupModels,
  modelKey,
  modelSuggestions,
  stillChoosable,
  type ChoosableModel,
} from "./modelChoice";

const m = (provider_id: string, provider_label: string, model: string): ChoosableModel => ({
  provider_id,
  provider_label,
  provider_kind: "openai",
  shared: false,
  model,
});

const models = [m("a", "Team", "gpt-big"), m("b", "Mine", "small-one"), m("a", "Team", "gpt-mini")];

describe("model choice", () => {
  it("groups by provider, in order, and searches models and providers", () => {
    const all = groupModels(models, "");
    expect(all.map((g) => [g.label, g.models.map((x) => x.model)])).toEqual([
      ["Team", ["gpt-big", "gpt-mini"]],
      ["Mine", ["small-one"]],
    ]);
    expect(groupModels(models, "MINI").map((g) => g.models.map((x) => x.model))).toEqual([["gpt-mini"]]);
    expect(groupModels(models, "mine").map((g) => g.label)).toEqual(["Mine"]);
    expect(groupModels(models, "nothing")).toEqual([]);
  });

  it("names providers as asked", () => {
    expect(groupModels(models, "", (x) => `${x.provider_label}!`)[0]?.label).toBe("Team!");
  });

  it("the next message's choice wins over the kept one", () => {
    const kept = { provider_id: "a", provider_label: "Team", model: "gpt-big", refused_here_only: false };
    const next = { provider_id: "b", provider_label: "Mine", model: "small-one" };
    expect(activeChoice(next, kept)).toEqual({ kind: "next", model: "small-one", provider: "Mine" });
    expect(activeChoice(null, kept)).toEqual({
      kind: "kept",
      model: "gpt-big",
      provider: "Team",
      refused: null,
      hereOnly: false,
    });
    expect(activeChoice(null, null)).toBeNull();
    expect(currentKey(next, kept)).toBe(modelKey(next));
    expect(currentKey(null, kept)).toBe(modelKey(kept));
    expect(currentKey(null, undefined)).toBeNull();
  });

  it("a model for the next message goes when it can no longer be chosen", () => {
    const next = { provider_id: "a", provider_label: "Team", model: "gpt-big" };
    expect(stillChoosable(next, models)).toBe(next);
    expect(stillChoosable(next, [])).toBeNull();
    expect(stillChoosable(next, undefined)).toBe(next);
    // The same name through another provider is another choice.
    expect(stillChoosable({ ...next, provider_id: "b" }, models)).toBeNull();
  });
});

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
