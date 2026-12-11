// Sample text in other languages, on purpose. cspell:ignore equipe Équipe
import { describe, expect, it } from "vitest";
import { matchesSearch, messageStrings, normalizeSearch } from "./search";

describe("search", () => {
  it("ignores case and accents", () => {
    expect(normalizeSearch("Équipe Ça")).toBe("equipe ca");
    expect(matchesSearch("equipe", "Notre Équipe")).toBe(true);
  });

  it("needs every word, in any field", () => {
    expect(matchesSearch("quiet hours", "Notifications", "Use quiet hours")).toBe(true);
    expect(matchesSearch("quiet budget", "Notifications", "Use quiet hours")).toBe(false);
    expect(matchesSearch("  ", "anything")).toBe(true);
  });

  it("collects strings under catalog paths", () => {
    const m = { a: { b: "One", c: { d: "Two" } }, e: "Three" };
    expect(messageStrings(m, ["a", "e", "missing.path"])).toBe("One Two Three");
  });
});
