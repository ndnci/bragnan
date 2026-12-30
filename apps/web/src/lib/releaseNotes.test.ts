import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { itemsOf, parseNotes, ReleaseNotes } from "./releaseNotes";

describe("release notes", () => {
  it("reads headings, items that run over several lines, and paragraphs", () => {
    const notes = [
      "### Accounts",
      "- Change your password in **My Bragnan**; your other",
      "  devices are signed out.",
      "- A second item.",
      "",
      "One paragraph",
      "on two lines.",
    ].join("\n");
    expect(parseNotes(notes)).toEqual([
      { kind: "heading", text: "Accounts" },
      {
        kind: "list",
        items: [
          "Change your password in **My Bragnan**; your other devices are signed out.",
          "A second item.",
        ],
      },
      { kind: "paragraph", text: "One paragraph on two lines." },
    ]);
  });

  it("never turns the notes into HTML, and links only to https", () => {
    const html = renderToStaticMarkup(
      createElement(ReleaseNotes, {
        notes: "- <img src=x onerror=alert(1)> [ok](https://example.org) [no](javascript:alert(1)) `code`",
      }),
    );
    expect(html).not.toContain("<img");
    expect(html).toContain("&lt;img");
    expect(html).toContain('href="https://example.org"');
    expect(html).not.toContain('href="javascript');
    expect(html).toContain("<code");
  });

  it("counts the items over all the lists, for what goes under one", () => {
    const notes = "### A\n- One\n  goes on.\n- Two.\n\nWords.\n\n### B\n- Three.";
    expect(itemsOf(notes)).toBe(3);
    const html = renderToStaticMarkup(
      createElement(ReleaseNotes, { notes, under: (item) => createElement("i", null, `picture ${item}`) }),
    );
    expect(html).toContain("One goes on.<i>picture 0</i>");
    expect(html).toContain("Three.<i>picture 2</i>");
  });
});
