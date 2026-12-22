// Sample text in French, on purpose. cspell:ignore serveur
import { describe, expect, it } from "vitest";
import { hasVoice, providerKind, providerName } from "./providers";

const catalog = [
  { kind: "openrouter", label: "OpenRouter" },
  { kind: "openai_compatible", label: "OpenAI-compatible server" },
  { kind: "ollama", label: "Ollama (local)" },
];

describe("providerName", () => {
  it("shows the real provider after the name someone gave it", () => {
    expect(providerName({ label: "Personal", kind: "openrouter" }, catalog)).toBe("Personal (OpenRouter)");
    expect(providerName({ label: "Home", kind: "openai_compatible" }, catalog)).toBe(
      "Home (OpenAI-compatible server)",
    );
  });

  it("shows it once when the name says the same, whatever its case", () => {
    expect(providerName({ label: "OpenRouter", kind: "openrouter" }, catalog)).toBe("OpenRouter");
    expect(providerName({ label: " openrouter ", kind: "openrouter" }, catalog)).toBe("OpenRouter");
  });

  it("keeps what someone wrote in brackets themselves", () => {
    expect(providerName({ label: "OpenRouter (work)", kind: "openrouter" }, catalog)).toBe(
      "OpenRouter (work) (OpenRouter)",
    );
  });

  it("names the models of this server in the person's language, whatever their label", () => {
    const p = { label: "This server", kind: "local_models" };
    expect(providerName(p, catalog, "Ce serveur")).toBe("Ce serveur");
    expect(providerName(p, undefined)).toBe("This server");
  });

  it("leaves out what the catalog adds in brackets", () => {
    expect(providerName({ label: "Home", kind: "ollama" }, catalog)).toBe("Home (Ollama)");
    expect(providerName({ label: "Ollama", kind: "ollama" }, catalog)).toBe("Ollama (local)");
    expect(providerName({ label: "Ollama (local)", kind: "ollama" }, catalog)).toBe("Ollama (local)");
  });

  it("falls back to the kind while the catalog loads or does not know it", () => {
    expect(providerName({ label: "Personal", kind: "openrouter" }, undefined)).toBe("Personal (openrouter)");
    expect(providerName({ label: "Old", kind: "gone" }, catalog)).toBe("Old (gone)");
  });
});

describe("providerKind", () => {
  it("is null when it would repeat the name", () => {
    expect(providerKind({ label: "Personal", kind: "openrouter" }, catalog)).toBe("OpenRouter");
    expect(providerKind({ label: "OPENROUTER", kind: "openrouter" }, catalog)).toBeNull();
  });
});

describe("hasVoice", () => {
  const can = (transcription: boolean, speech: boolean) => ({ transcription, speech });
  const kinds = [
    { kind: "openai", capabilities: can(true, true) },
    { kind: "anthropic", capabilities: can(false, false) },
    { kind: "local_models", capabilities: can(true, false) },
  ];
  const provider = { kind: "openai", enabled: true, built_in: false, models: [] };

  it("follows what the kind can do, once it is known", () => {
    expect(hasVoice(provider, kinds)).toBe(true);
    expect(hasVoice({ ...provider, kind: "anthropic" }, kinds)).toBe(false);
    expect(hasVoice({ ...provider, enabled: false }, kinds)).toBe(false);
    expect(hasVoice(provider, undefined)).toBe(false);
  });

  it("asks this server for an installed model that does it", () => {
    const here = { ...provider, kind: "local_models", built_in: true };
    expect(hasVoice(here, kinds)).toBe(false);
    expect(hasVoice({ ...here, models: [{ uses: ["chat"] }] }, kinds)).toBe(false);
    expect(hasVoice({ ...here, models: [{ uses: ["transcription"] }] }, kinds)).toBe(true);
  });
});
