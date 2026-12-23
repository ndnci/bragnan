import { describe, expect, it } from "vitest";
import { parseInline, parseMarkdown, plainText, spokenText, type Block, type Inline } from "./markdown";

const text = (value: string): Inline => ({ kind: "text", text: value });
const only = (source: string): Block => {
  const blocks = parseMarkdown(source);
  expect(blocks).toHaveLength(1);
  return blocks[0]!;
};

describe("blocks", () => {
  it("reads headings, paragraphs, quotes, rules and code", () => {
    const blocks = parseMarkdown(
      "# Weather #\n\nForecasts for\nyour places.\n\n> said\n> twice\n\n---\n\n```js\nlet a = 1;\n```",
    );
    expect(blocks).toEqual([
      { kind: "heading", level: 1, content: [text("Weather")] },
      { kind: "paragraph", content: [text("Forecasts for"), { kind: "break" }, text("your places.")] },
      {
        kind: "quote",
        blocks: [{ kind: "paragraph", content: [text("said"), { kind: "break" }, text("twice")] }],
      },
      { kind: "rule" },
      { kind: "code", lang: "js", text: "let a = 1;", closed: true },
    ]);
  });

  it("joins the lines of a paragraph when asked, as files wrapped by hand want", () => {
    expect(parseMarkdown("one\ntwo", { breaks: false })).toEqual([
      { kind: "paragraph", content: [text("one two")] },
    ]);
  });

  it("keeps a code block that is still being written open, whatever is in it", () => {
    expect(only("```python\n# not a title\n| a | b |")).toEqual({
      kind: "code",
      lang: "python",
      text: "# not a title\n| a | b |",
      closed: false,
    });
    expect(only("~~~~\n```\n~~~\n~~~~")).toEqual({ kind: "code", lang: "", text: "```\n~~~", closed: true });
  });

  it("ends a block that was left open with a text that is finished", () => {
    expect(parseMarkdown('```view:cards\n{"title":', { whole: true })).toEqual([
      { kind: "code", lang: "view:cards", text: '{"title":', closed: true },
    ]);
  });

  it("nests lists, numbers them from where they start and ticks boxes", () => {
    const list = only("3. three\n   - [x] done\n   - [ ] left\n4. four\n\n   more about four");
    expect(list).toMatchObject({ kind: "list", ordered: true, start: 3 });
    if (list.kind !== "list") return;
    expect(list.items).toHaveLength(2);
    expect(list.items[0]!.blocks[1]).toMatchObject({
      kind: "list",
      ordered: false,
      items: [{ checked: true }, { checked: false }],
    });
    expect(list.items[1]!.blocks).toHaveLength(2);
  });

  it("starts another list when the marks change from dots to numbers", () => {
    expect(parseMarkdown("- one\n- two\n\n1. first").map((b) => b.kind)).toEqual(["list", "list"]);
  });

  it("does not take a year or a dash in a sentence for a list", () => {
    expect(only("It was good.\n1984. A year").kind).toBe("paragraph");
    expect(only("-5 degrees").kind).toBe("paragraph");
  });

  it("reads tables, their sides and the bars written in a cell", () => {
    expect(only("| City | Cost |\n|:---|---:|\n| Porto | 1 \\| 2 |\n| Faro |")).toEqual({
      kind: "table",
      align: ["start", "end"],
      head: [[text("City")], [text("Cost")]],
      rows: [
        [[text("Porto")], [text("1 | 2")]],
        [[text("Faro")], []],
      ],
    });
    expect(only("a | b").kind).toBe("paragraph");
  });

  it("reads formulas on their own lines, in both writings", () => {
    expect(only("$$\nE = mc^2\n$$")).toEqual({ kind: "math", text: "E = mc^2" });
    expect(only("$$a+b$$")).toEqual({ kind: "math", text: "a+b" });
    expect(only("\\[\na+b\n\\]")).toEqual({ kind: "math", text: "a+b" });
  });

  it("ends on anything, quickly", () => {
    const odd = `${"> ".repeat(400)}x\n${"- ".repeat(400)}\n${"*_`[(".repeat(4000)}\n${"| ".repeat(2000)}\n|-`;
    const began = performance.now();
    parseMarkdown(odd);
    expect(performance.now() - began).toBeLessThan(1000);
  });
});

describe("words", () => {
  it("reads emphasis, code, strikes and what is escaped", () => {
    expect(parseInline("**Add** a `pl*ace*`, *then* ~~not~~ \\*this\\*")).toEqual([
      { kind: "strong", content: [text("Add")] },
      text(" a "),
      { kind: "code", text: "pl*ace*" },
      text(", "),
      { kind: "em", content: [text("then")] },
      text(" "),
      { kind: "strike", content: [text("not")] },
      text(" *this*"),
    ]);
    expect(parseInline("***both***")).toEqual([
      { kind: "strong", content: [{ kind: "em", content: [text("both")] }] },
    ]);
  });

  it("leaves names with underscores, sums and lone marks alone", () => {
    for (const plain of ["snake_case_name", "2 * 3 * 4", "5 ** 2", "a * b", "~5 km", "**unfinished"])
      expect(parseInline(plain)).toEqual([text(plain)]);
  });

  it("links to the web and to mail only, bare addresses included", () => {
    expect(parseInline("[site](https://example.org/a_(b))")).toEqual([
      { kind: "link", href: "https://example.org/a_(b)", content: [text("site")] },
    ]);
    expect(parseInline("see https://example.org/x.")).toEqual([
      text("see "),
      { kind: "link", href: "https://example.org/x", content: [text("https://example.org/x")] },
      text("."),
    ]);
    expect(parseInline("[write](mailto:a@example.org)")).toMatchObject([{ kind: "link" }]);
    for (const bad of ["javascript:alert(1)", "data:text/html,x", "//x.example", "java\tscript:x"])
      expect(JSON.stringify(parseInline(`[bad](${bad})`))).not.toContain('"link"');
  });

  it("tells a picture from Files from one of the web", () => {
    const id = "0190b5a0-0000-7000-8000-000000000001";
    expect(parseInline(`![a cat](file:${id})`)).toEqual([{ kind: "image", file: id, alt: "a cat" }]);
    expect(parseInline("![a cat](https://x.example/cat.png)")).toEqual([
      { kind: "link", href: "https://x.example/cat.png", content: [text("a cat")] },
    ]);
  });

  it("reads formulas in a sentence, never prices", () => {
    expect(parseInline("so $a^2$ and \\(b\\)")).toEqual([
      text("so "),
      { kind: "math", text: "a^2" },
      text(" and "),
      { kind: "math", text: "b" },
    ]);
    expect(parseInline("from $5 to $10")).toEqual([text("from $5 to $10")]);
  });
});

describe("without the marks", () => {
  it("gives the words alone", () => {
    expect(plainText("## Trip\n\n- **Porto**, [map](https://x.example)\n- [x] Faro")).toBe(
      "Trip\n\n• Porto, map\n✓ Faro",
    );
    expect(plainText("| City | Cost |\n|---|---|\n| Porto | 12 |")).toBe("City: Porto, Cost: 12");
  });

  it("says an answer as it should be heard", () => {
    expect(spokenText("# Plan\nSee [docs](https://x.example/y).\n\n```js\nlet a;\n```", "(code)")).toBe(
      "Plan\nSee docs.\n(code)",
    );
    expect(spokenText("Go to https://x.example/y now", "(code)")).toBe("Go to now");
  });
});
