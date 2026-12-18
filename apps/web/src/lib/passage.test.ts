// Sample text in French, on purpose. cspell:ignore ouverture congés payés durent cinq semaines Texte CONGES
import { describe, expect, it } from "vitest";
import { body, excerpt, queryWords } from "./passage";

const handbook = [
  "# Employee handbook",
  "",
  "# Holidays",
  "",
  "Everyone gets twenty-seven days of paid holidays a year, taken in agreement with the team.",
  "",
  "Unused days move to the next year, up to five.",
].join("\n");

describe("search passages", () => {
  it("leave heading lines out and keep the text", () => {
    expect(body(handbook)).toBe(
      "Everyone gets twenty-seven days of paid holidays a year, taken in agreement with the team.\n" +
        "Unused days move to the next year, up to five.",
    );
    expect(excerpt(handbook, "paid holidays")).toContain("twenty-seven days of paid holidays");
  });

  it("start near the first word found, cut between words", () => {
    const long = `${"Opening words come first. ".repeat(30)}The library is open to guests after six. ${"Closing words. ".repeat(30)}`;
    const e = excerpt(long, "library guests", 120);
    expect(e).toMatch(/^…/);
    expect(e).toMatch(/…$/);
    expect(e).toContain("The library is open to guests after six.");
    expect(e.length).toBeLessThanOrEqual(122);
    expect(e).not.toMatch(/^…\S*[a-z]Opening/);
  });

  it("start at the beginning when only the meaning matches", () => {
    const long = `Vacation policy explained. ${"More text here. ".repeat(40)}`;
    const e = excerpt(long, "holidays", 80);
    expect(e.startsWith("Vacation policy explained.")).toBe(true);
    expect(e.endsWith("…")).toBe(true);
  });

  it("find words without minding accents and case", () => {
    const long = `${"Texte d’ouverture. ".repeat(30)}Les congés payés durent cinq semaines. ${"Fin. ".repeat(30)}`;
    expect(excerpt(long, "CONGES", 100)).toContain("Les congés payés");
    expect(queryWords("how many days off, do we get?")).toEqual([
      "how",
      "many",
      "days",
      "off",
      "do",
      "we",
      "get",
    ]);
  });
});
