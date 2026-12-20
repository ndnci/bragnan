import { describe, expect, it } from "vitest";
import { creates, MODEL_USES, modelGroups, modelsFor, modelUse, thinks, USE_ICONS } from "./modelUses";

const provider = {
  default_model: "gpt-mini",
  models: [
    { id: "gpt-big", uses: ["chat"] },
    { id: "gpt-image", uses: ["image"] },
    { id: "both", uses: ["chat", "image"] },
    { id: "unsorted" },
  ],
};

describe("what models are for", () => {
  it("each kind of creation has its own icon", () => {
    expect(new Set(MODEL_USES.map((u) => USE_ICONS[u])).size).toBe(MODEL_USES.length);
    expect(modelUse("video")).toBe("video");
    expect(modelUse("balanced")).toBeUndefined();
  });

  it("lists the models of one use, and those nobody sorted", () => {
    expect(modelsFor(provider, "image")).toEqual(["gpt-image", "both", "unsorted"]);
    expect(modelsFor(provider, "chat")).toEqual(["gpt-big", "both", "unsorted", "gpt-mini"]);
    expect(modelsFor(undefined, "chat")).toEqual([]);
  });

  it("puts the models made for a use first, and leaves none out", () => {
    const listed = {
      kind: "openai",
      models: [{ id: "gpt", uses: ["chat"] }, { id: "whisper", uses: ["transcription"] }, { id: "unsorted" }],
    };
    expect(modelGroups(listed, "transcription")).toEqual({ fit: ["whisper", "unsorted"], others: ["gpt"] });
    expect(modelGroups(listed)).toEqual({ fit: ["gpt", "whisper", "unsorted"], others: [] });
    // Gemini's models that answer are those that listen.
    expect(modelGroups({ ...listed, kind: "gemini" }, "transcription").fit).toEqual(["gpt", "unsorted"]);
    expect(modelGroups(undefined, "chat")).toEqual({ fit: [], others: [] });
  });

  it("tells the services that only create from those that answer", () => {
    const studio = { capabilities: { chat: false, video: true } };
    expect(thinks(studio)).toBe(false);
    expect(creates(studio, "video")).toBe(true);
    expect(creates(studio, "music")).toBe(false);
    // A provider the catalog does not know yet is not left out.
    expect(thinks(undefined)).toBe(true);
    expect(creates(undefined, "image")).toBe(false);
  });
});
