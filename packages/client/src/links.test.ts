import { describe, expect, it } from "vitest";
import { linkCards, wordsOf } from "./links";
import { parseMarkdown } from "./markdown";

const cards = (source: string) => {
  const found = linkCards(parseMarkdown(source, { whole: true, app: true })[0]!);
  return found && found.map((c) => [c.url, c.title ?? null, wordsOf(c.said).trim()]);
};

describe("links shown as cards", () => {
  it("makes cards of a list whose items begin with a link, and keeps their words", () => {
    expect(
      cards(
        "- [Rail Europe](https://rail.example/): tickets for all of Europe\n- **[Night trains](https://night.example/map)** — a map\n- https://plain.example/",
      ),
    ).toEqual([
      ["https://rail.example/", "Rail Europe", "tickets for all of Europe"],
      ["https://night.example/map", "Night trains", "a map"],
      ["https://plain.example/", null, ""],
    ]);
  });

  it("makes cards of links alone on their lines", () => {
    expect(cards("https://one.example/a")).toEqual([["https://one.example/a", null, ""]]);
    expect(cards("[One](https://one.example/a)\n[Two](https://two.example/b)")).toEqual([
      ["https://one.example/a", "One", ""],
      ["https://two.example/b", "Two", ""],
    ]);
  });

  it("leaves everything else as it was written", () => {
    for (const source of [
      "See [One](https://one.example/a) first.",
      "[One](https://one.example/a) is the best one.",
      "- [One](https://one.example/a)",
      "- [One](https://one.example/a)\n- and nothing else",
      "1. [One](https://one.example/a)\n2. [Two](https://two.example/b)",
      "- [ ] [One](https://one.example/a)\n- [ ] [Two](https://two.example/b)",
      "- [One](https://one.example/a) or [Two](https://two.example/b)\n- [Three](https://three.example/c)",
      "- [Files](/files)\n- [Tasks](/tasks)",
      `- [One](https://one.example/a): ${"word ".repeat(80)}\n- [Two](https://two.example/b)`,
      `${"- [One](https://one.example/a)\n".repeat(25)}`,
    ])
      expect(cards(source), source).toBeNull();
  });
});
