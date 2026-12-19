import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Markdown, parseBlocks } from "./markdown";

const html = (source: string) => renderToStaticMarkup(createElement(Markdown, { source, className: "m" }));

describe("Markdown written by others", () => {
  it("reads headings, paragraphs, lists, quotes and code", () => {
    const blocks = parseBlocks(
      "# Weather\n\nForecasts for\nyour places.\n\n- one\n- two\n\n1. first\n\n> said\n\n```\nlet a = 1;\n```\n---",
    );
    expect(blocks.map((b) => b.kind)).toEqual([
      "heading",
      "paragraph",
      "list",
      "list",
      "quote",
      "code",
      "rule",
    ]);
    expect(blocks[1]).toEqual({ kind: "paragraph", text: "Forecasts for your places." });
    expect(html("## Use\n\n- **Add** a `place`\n- *then* ask")).toBe(
      '<div dir="auto" class="markdown m"><h3>Use</h3><ul><li><strong>Add</strong> a <code>place</code></li><li><em>then</em> ask</li></ul></div>',
    );
  });

  it("never makes HTML, scripts or remote pictures", () => {
    const out = html('<script>alert(1)</script>\n\n<img src="https://x.example/a.png" onerror="x">');
    expect(out).not.toContain("<script");
    expect(out).not.toContain("<img");
    expect(out).toContain("&lt;script&gt;");
    expect(html("![a cat](https://x.example/cat.png)")).toBe(
      '<div dir="auto" class="markdown m"><p>a cat</p></div>',
    );
  });

  it("links only to the web", () => {
    expect(html("[site](https://example.org)")).toBe(
      '<div dir="auto" class="markdown m"><p><a href="https://example.org" target="_blank" rel="noopener noreferrer nofollow">site</a></p></div>',
    );
    expect(html("[bad](javascript:alert(1))")).not.toContain("<a");
  });
});
