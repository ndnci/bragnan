import { describe, expect, it } from "vitest";
import limits from "../../../contracts/limits.json";
import {
  activeChoice,
  currentKey,
  groupModels,
  modelKey,
  MOST_COMPARED,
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
  it("compares as many models as the server takes", () => {
    expect(MOST_COMPARED).toBe(limits.comparedModels.value);
  });

  it("groups by provider, in order", () => {
    const all = groupModels(models);
    expect(all.map((g) => [g.label, g.models.map((x) => x.model)])).toEqual([
      ["Team", ["gpt-big", "gpt-mini"]],
      ["Mine", ["small-one"]],
    ]);
  });

  it("names providers as asked", () => {
    expect(groupModels(models, (x) => `${x.provider_label}!`)[0]?.label).toBe("Team!");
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
