// Names of languages in their own writing. cspell:ignore Français polski Polski
import { describe, expect, it } from "vitest";
import {
  LANGUAGES,
  other,
  ownName,
  pairFrom,
  readBy,
  speaks,
  speechTag,
  withLanguage,
  type Line,
} from "./interpreter";

describe("two people, two languages", () => {
  it("knows every language of ISO 639-1 once, by a name of its own", () => {
    expect(LANGUAGES.length).toBe(183);
    expect(new Set(LANGUAGES.map((l) => l.code)).size).toBe(183);
    expect(new Set(LANGUAGES.map((l) => l.name)).size).toBe(183);
    expect(ownName("fr")).toBe("Français");
    expect(ownName("en")).toBe("English");
  });

  it("begins with the languages kept, or that of the app and another one", () => {
    expect(pairFrom(["pl", "ja"], "fr")).toEqual(["pl", "ja"]);
    expect(pairFrom(null, "fr")).toEqual(["fr", "en"]);
    expect(pairFrom(["fr", "fr"], "en")).toEqual(["en", "es"]);
    expect(pairFrom(["fr", "klingon"], "en")).toEqual(["en", "es"]);
  });

  it("never has the same language on both sides", () => {
    expect(withLanguage(["fr", "en"], 0, "de")).toEqual(["de", "en"]);
    expect(withLanguage(["fr", "en"], 1, "de")).toEqual(["fr", "de"]);
    expect(withLanguage(["fr", "en"], 0, "en")).toEqual(["en", "fr"]);
    expect(withLanguage(["fr", "en"], 1, "fr")).toEqual(["en", "fr"]);
  });

  it("names a language as recognitions do, and knows the voices that speak it", () => {
    expect(["fr", "en", "zh", "pt", "pl"].map(speechTag)).toEqual([
      "fr-FR",
      "en-US",
      "zh-CN",
      "pt-PT",
      "pl-PL",
    ]);
    expect(speaks("fr_CA", "fr")).toBe(true);
    expect(speaks("no-NO", "nb")).toBe(true);
    expect(speaks("en-GB", "fr")).toBe(false);
  });

  it("gives each side what was said in its own language", () => {
    const line: Line = { run: "r", side: 0, pair: ["fr", "en"], said: "Merci", interpreted: "Thank you" };
    expect(readBy(line, 0)).toBe("Merci");
    expect(readBy(line, 1)).toBe("Thank you");
    expect(readBy({ ...line, interpreted: null }, other(0))).toBeNull();
  });
});
