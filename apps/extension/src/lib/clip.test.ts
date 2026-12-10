import { describe, expect, it } from "vitest";
import { clipBody, defaultChoices, LIMITS, originPattern, shareable, type PageCapture } from "./clip";

const page = (p: Partial<PageCapture> = {}): PageCapture => ({
  url: "https://example.org/a",
  title: "A page",
  selection: "",
  text: "Some text",
  readable: true,
  ...p,
});

describe("sharing", () => {
  it("only shares web pages", () => {
    expect(shareable("https://example.org/")).toBe(true);
    expect(shareable("http://192.168.1.4:3000/x")).toBe(true);
    for (const u of ["chrome://settings", "about:blank", "file:///tmp/a", "https://u:p@x.org", "nope"]) {
      expect(shareable(u), u).toBe(false);
    }
  });

  it("asks only for the instance's origin", () => {
    expect(originPattern("https://bragnan.example.net/base")).toBe("https://bragnan.example.net/*");
    expect(originPattern("http://localhost:13000")).toBe("http://localhost:13000/*");
  });

  it("sends the selection when there is one, else the page text, never a screenshot by default", () => {
    expect(defaultChoices(page({ selection: "  picked " }))).toEqual({
      selection: true,
      text: false,
      screenshot: false,
    });
    expect(defaultChoices(page())).toEqual({ selection: false, text: true, screenshot: false });
    expect(defaultChoices(page({ text: " ", readable: false }))).toEqual({
      selection: false,
      text: false,
      screenshot: false,
    });
  });

  it("sends only what was chosen, within the server's limits", () => {
    const p = page({ selection: "picked", text: "x".repeat(LIMITS.text + 10), title: "t".repeat(600) });
    const body = clipBody(
      p,
      { selection: false, text: true, screenshot: false },
      { screenshot: "data:image/jpeg;base64,AAA", note: "  ", ask: true },
    );
    expect(body.selection).toBeUndefined();
    expect(body.screenshot).toBeUndefined();
    expect(body.note).toBeUndefined();
    expect(body.text?.length).toBe(LIMITS.text);
    expect(body.title?.length).toBe(LIMITS.title);
    expect(body.ask).toBe(true);
  });

  it("does not split an emoji at the limit", () => {
    const body = clipBody(
      page({ title: "a".repeat(LIMITS.title - 1) + "😀😀" }),
      { selection: false, text: false, screenshot: false },
      { note: "", ask: false },
    );
    expect(body.title?.endsWith("😀")).toBe(true);
    expect(Array.from(body.title ?? "").length).toBe(LIMITS.title);
  });
});
