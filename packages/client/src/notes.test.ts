// cspell:ignore avel
import { describe, expect, it } from "vitest";
import { inlineText, parseInline } from "./markdown";
import {
  chosenName,
  discussions,
  findQuote,
  noteKey,
  noteLink,
  noteName,
  quoted,
  writingName,
} from "./notes";

describe("names between double brackets", () => {
  it("lead to a file, with or without words of their own", () => {
    expect(noteLink("Trip to Porto")).toEqual({ name: "Trip to Porto", label: "Trip to Porto" });
    expect(noteLink("Budget.md|the money")).toEqual({ name: "Budget.md", label: "the money" });
    expect(noteLink("Work/Plan#Dates")).toEqual({ name: "Plan", label: "Work/Plan#Dates" });
    expect(noteLink("Hotel\\|where")).toEqual({ name: "Hotel", label: "where" });
    expect(noteLink("  ")).toBeNull();
    expect(noteLink("#Heading")).toBeNull();
  });

  it("are compared without their ending nor their case", () => {
    expect(noteKey(" Budget.MD ")).toBe("budget");
    expect(noteName("a.md.txt")).toBe("a.md.txt");
  });

  it("are read in a note only, never in code", () => {
    const line = "See [[Trip to Porto|the trip]], **[[a_b_c]]** and `[[code]]`, [[ ]] or [[open";
    const read = parseInline(line, { notes: true });
    expect(read.filter((t) => t.kind === "note")).toEqual([
      { kind: "note", name: "Trip to Porto", label: "the trip" },
    ]);
    expect(read.find((t) => t.kind === "strong")).toEqual({
      kind: "strong",
      content: [{ kind: "note", name: "a_b_c", label: "a_b_c" }],
    });
    expect(inlineText(read)).toContain("See the trip, a_b_c and [[code]]");
    expect(parseInline("[[a]]").some((t) => t.kind === "note")).toBe(false);
  });
});

describe("a name being written", () => {
  const at = (text: string) => [text.replace("^", ""), text.indexOf("^")] as const;

  it("is found from its brackets to the cursor", () => {
    expect(writingName(...at("a [[Tri^"))).toEqual({ from: 4, words: "Tri" });
    expect(writingName(...at("[[^"))).toEqual({ from: 2, words: "" });
    expect(writingName(...at("[[Trip]] ^"))).toBeNull();
    expect(writingName(...at("[[Trip|wo^"))).toBeNull();
    expect(writingName(...at("[[Trip\n^"))).toBeNull();
    expect(writingName(...at("`if [[ -f^"))).toBeNull();
    expect(writingName(...at("[^[Trip"))).toBeNull();
  });

  it("is written whole, its brackets closed once", () => {
    const write = (marked: string, name: string) => {
      const [text, cursor] = at(marked);
      const c = chosenName(text, cursor, name)!;
      return text.slice(0, c.from) + c.insert + text.slice(c.to);
    };
    expect(write("See [[Tri^ then", "Trip to Porto.md")).toBe("See [[Trip to Porto]] then");
    expect(write("See [[Tri^]] then", "Trip to Porto.md")).toBe("See [[Trip to Porto]] then");
    expect(write("See [[Tr^avel|x]]", "Trip.md")).toBe("See [[Trip|x]]");
    expect(write("[[^", "plan.pdf")).toBe("[[plan.pdf]]");
  });
});

describe("the words a comment is about", () => {
  it("are kept on one line, and cut when they are long", () => {
    expect(quoted("  the\n budget ")).toBe("the budget");
    expect(quoted("a".repeat(600))).toHaveLength(500);
  });

  it("are found again over several pieces of the page", () => {
    const pieces = ["The ", "budget", " is 300.", "Next year"];
    expect(findQuote(pieces, "budget is 300. Next")).toEqual({ from: [1, 0], to: [3, 4] });
    expect(findQuote(pieces, "The bud…")).toEqual({ from: [0, 0], to: [1, 3] });
    expect(findQuote(pieces, "400")).toBeNull();
    expect(findQuote(pieces, " ")).toBeNull();
  });
});

it("comments are read by discussion, the settled ones apart", () => {
  const all = [
    { id: "1" },
    { id: "2", resolved_at: "2026-12-26T10:00:00Z" },
    { id: "3", parent_id: "1" },
    { id: "4", parent_id: "2" },
    { id: "5" },
  ];
  const { open, settled } = discussions(all);
  expect(open.map(([c, a]) => [c.id, a.map((x) => x.id)])).toEqual([
    ["1", ["3"]],
    ["5", []],
  ]);
  expect(settled.map(([c, a]) => [c.id, a.length])).toEqual([["2", 1]]);
});
