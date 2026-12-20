// cspell:ignore Préparer réunion preparer
import { describe, expect, it } from "vitest";
import { matches, titleOf } from "./skills";

describe("skills", () => {
  it("finds a skill by its words, without accents or order", () => {
    expect(matches("reunion preparer", "Préparer une réunion", "meeting-prep")).toBe(true);
    expect(matches("meeting", "Préparer une réunion", "meeting-prep")).toBe(true);
    expect(matches("", "Anything")).toBe(true);
    expect(matches("budget", "Préparer une réunion", undefined)).toBe(false);
  });

  it("proposes a title people can read", () => {
    expect(titleOf("weekly-review")).toBe("Weekly review");
  });
});
