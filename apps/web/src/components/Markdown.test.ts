import { NextIntlClientProvider } from "next-intl";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { MantineProvider } from "@mantine/core";
import { describe, expect, it } from "vitest";
import { withLimits } from "@bragnan/i18n/limits";
import catalog from "@bragnan/i18n/messages/en.json";
import { Markdown } from "./Markdown";

const messages = withLimits(catalog, "en");

const html = (source: string, wrapped = false) => {
  const text = createElement(Markdown, { source, className: "m", wrapped });
  const intl = createElement(NextIntlClientProvider, { locale: "en", messages } as never, text);
  const out = renderToStaticMarkup(createElement(MantineProvider, null, intl));
  return /<div dir="auto" class="markdown m">(.*)<\/div>/s.exec(out)![1]!;
};

// What the text means is tested where it is read (packages/client/src/markdown.test.ts).
describe("Markdown written by others", () => {
  it("shows headings below the title of the page, lists, emphasis and code", () => {
    expect(html("## Use\n\n- **Add** a `place`\n- *then* ask")).toBe(
      "<h3>Use</h3><ul><li><strong>Add</strong> a <code>place</code></li><li><em>then</em> ask</li></ul>",
    );
    expect(html("3. three\n4. four")).toBe('<ol start="3"><li>three</li><li>four</li></ol>');
  });

  it("keeps the line breaks of an answer, not those of a file wrapped by hand", () => {
    expect(html("one\ntwo")).toBe("<p>one<br/>two</p>");
    expect(html("one\ntwo", true)).toBe("<p>one two</p>");
  });

  it("shows tables that scroll by themselves, with their headings", () => {
    const out = html("| City | Cost |\n|---|---:|\n| Porto | 12 |");
    expect(out).toContain('role="group" aria-label="Table" tabindex="0"');
    expect(out).toContain('<th scope="col">City</th><th scope="col" style="text-align:end">Cost</th>');
    expect(out).toContain('<td>Porto</td><td style="text-align:end">12</td>');
  });

  it("says which boxes are ticked", () => {
    const out = html("- [x] tickets\n- [ ] hotel");
    expect(out).toContain('aria-label="Done"');
    expect(out).toContain('aria-label="Not done"');
  });

  it("shows code and formulas as they were written until they are drawn", () => {
    expect(html("```js\nlet a = 1 < 2;\n```")).toContain(
      '<pre tabindex="0"><code>let a = 1 &lt; 2;</code></pre>',
    );
    expect(html("$$\na^2\n$$")).toContain("<code>a^2</code>");
  });

  it("never makes HTML, scripts or remote pictures", () => {
    const out = html('<script>alert(1)</script>\n\n<img src="https://x.example/a.png" onerror="x">');
    expect(out).not.toContain("<script");
    expect(out).not.toContain("<img");
    expect(out).toContain("&lt;script&gt;");
    // A picture of the web is a link: loading it would tell its owner who reads what.
    const picture = html("![a cat](https://x.example/cat.png)");
    expect(picture).not.toContain("<img");
    expect(picture).toContain(">a cat</a>");
    expect(html("![a cat](file:0190b5a0-0000-7000-8000-000000000001)")).toContain(
      '<img src="/api/v1/files/0190b5a0-0000-7000-8000-000000000001/content',
    );
  });

  it("links only to the web", () => {
    expect(html("[site](https://example.org)")).toBe(
      '<p><a href="https://example.org" target="_blank" rel="noopener noreferrer nofollow">site</a></p>',
    );
    expect(html("[bad](javascript:alert(1))")).not.toContain("<a");
  });
});
