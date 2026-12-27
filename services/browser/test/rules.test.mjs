// Sample text in other languages, on purpose. cspell:ignore héllo jbsw ehpk pxpjbswy jbswyadpehpkapxp jbswy3dpehpk3pxp
// @ts-check
import { describe, expect, it } from "vitest";
import {
  bounded,
  checkInput,
  checkKey,
  checkPreview,
  checkTarget,
  checkUrl,
  contentType,
  fileName,
  keepable,
  pastTheErrorPage,
  maskKeys,
  previewHost,
  redact,
  showsKey,
  twoFactorKeys,
} from "../src/rules.mjs";

describe("rules", () => {
  it("opens http and https addresses only, without credentials", () => {
    expect(checkUrl("https://example.org/a?b=1")).toBe("https://example.org/a?b=1");
    expect(checkUrl("http://example.org")).toBe("http://example.org/");
    for (const bad of [
      "file:///etc/passwd",
      "javascript:alert(1)",
      "data:text/html,x",
      "chrome://settings",
      "https://u:p@example.org",
      "",
      "not a url",
    ]) {
      expect(() => checkUrl(bad), bad).toThrow();
    }
  });

  it("targets an element by role and name, or by text", () => {
    expect(checkTarget({ role: "button", name: "Send" })).toMatchObject({
      role: "button",
      name: "Send",
      exact: false,
    });
    expect(checkTarget({ text: "Next", nth: 1, exact: true })).toMatchObject({
      text: "Next",
      nth: 1,
      exact: true,
    });
    expect(() => checkTarget({})).toThrow();
    expect(() => checkTarget({ role: "button", text: "x" })).toThrow();
    expect(() => checkTarget({ role: "Button[0]" })).toThrow();
    expect(() => checkTarget({ text: "x", nth: -1 })).toThrow();
    expect(() => checkTarget({ text: "x".repeat(501) })).toThrow();
  });

  it("accepts plain keys and combinations", () => {
    for (const k of ["Enter", "Tab", "a", "Control+a", "Shift+Tab", "ArrowDown", "F5"])
      expect(checkKey(k)).toBe(k);
    for (const k of ["", "Enter Enter", "Control+Alt+Shift+Meta+a", "<script>"])
      expect(() => checkKey(k)).toThrow();
  });

  it("hides what password fields hold, longest first", () => {
    expect(redact('textbox "Password": hunter22\ntext: hunter2', ["hunter2", "hunter22"])).toBe(
      'textbox "Password": [hidden]\ntext: [hidden]',
    );
    expect(redact("nothing", [""])).toBe("nothing");
  });

  it("cuts long text and keeps file names plain", () => {
    expect(bounded("abcdef", 4)).toEqual({ text: "abcd", truncated: true });
    expect(bounded("abc", 4)).toEqual({ text: "abc", truncated: false });
    expect(fileName("../../etc/passwd")).toBe("passwd");
    expect(fileName("a\u0000b.pdf")).toBe("ab.pdf");
    expect(fileName("..")).toBe("download");
  });

  it("accepts live-view inputs within the viewport", () => {
    expect(checkInput({ kind: "click", x: 10, y: 20 })).toEqual({ kind: "click", x: 10, y: 20, count: 1 });
    expect(checkInput({ kind: "click", x: 1, y: 2, count: 2 })).toMatchObject({ count: 2 });
    expect(checkInput({ kind: "wheel", x: 1, y: 2, delta: -300 })).toMatchObject({ delta: -300 });
    expect(checkInput({ kind: "key", key: "Enter" })).toEqual({ kind: "key", key: "Enter" });
    expect(checkInput({ kind: "text", text: "héllo" })).toEqual({ kind: "text", text: "héllo" });
    for (const bad of [
      { kind: "click", x: -1, y: 0 },
      { kind: "click", x: "1", y: 2 },
      { kind: "wheel", x: 1, y: 1 },
      { kind: "key", key: "<x>" },
      { kind: "text", text: "" },
      { kind: "drag" },
    ]) {
      expect(() => checkInput(bad), JSON.stringify(bad)).toThrow();
    }
  });
});

describe("previews", () => {
  const html = Buffer.from("<p>hi</p>").toString("base64");
  it("checks the files, the entry and the capture size", () => {
    const v = checkPreview({
      files: { "ui/index.html": html },
      entry: "ui/index.html",
      width: 5000,
      theme: "dark",
    });
    expect(v.width).toBe(1600);
    expect(v.height).toBe(600);
    expect(v.theme).toBe("dark");
    expect(v.files.get("ui/index.html")?.toString()).toBe("<p>hi</p>");
    expect(() => checkPreview({ files: { "../x.html": html }, entry: "../x.html" })).toThrow();
    expect(() => checkPreview({ files: { "ui/a.html": html }, entry: "ui/b.html" })).toThrow();
    expect(() => checkPreview({ files: {}, entry: "x.html" })).toThrow();
    expect(contentType("ui/app.js")).toContain("javascript");
  });
  it("keeps sample data inside its script element", () => {
    const v = checkPreview({
      files: { "ui/index.html": html },
      entry: "ui/index.html",
      calls: { t: "</script><script>alert(1)</script>" },
    });
    const page = previewHost(v);
    expect(page).not.toContain("</script><script>alert");
    expect(page).toContain('sandbox="allow-scripts"');
  });

  it("finds two-step keys and hides them from what the model reads", () => {
    const page = [
      "Scan the code, or enter this key: JBSW Y3DP EHPK 3PXP",
      "Key: jbswy3dpehpk3pxpjbswy3dp",
      '<a href="otpauth://totp/Shop:ada?secret=JBSWY3DPEHPK3PXP&issuer=Shop">',
    ].join("\n");
    expect(twoFactorKeys(page)).toEqual([
      "otpauth://totp/Shop:ada?secret=JBSWY3DPEHPK3PXP&issuer=Shop",
      "JBSW Y3DP EHPK 3PXP",
      "jbswy3dpehpk3pxpjbswy3dp",
    ]);
    const masked = maskKeys(page);
    expect(masked).not.toMatch(/JBSW|jbswy3|otpauth/);
    expect(masked).toContain("enter this key: [two-step key]");
  });

  it("finds a key in the middle of a sentence", () => {
    for (const [text, key] of [
      ["Your key is JBSW Y3DP EHPK 3PXP then press Next", "JBSW Y3DP EHPK 3PXP"],
      ["type a JBSWY3DPEHPK3PXP on your phone", "JBSWY3DPEHPK3PXP"],
      ["or jbsw-y3dp-ehpk-3pxp-jb Copy", "jbsw-y3dp-ehpk-3pxp-jb"],
    ]) {
      expect(twoFactorKeys(text), text).toEqual([key]);
      expect(maskKeys(text)).toBe(text.replace(key, "[two-step key]"));
    }
  });

  it("is never kept busy by what a page holds", () => {
    // As in a font written in a page, then the worst that could be written on purpose.
    for (const text of [
      "ABCDEFGH".repeat(20_000) + "9",
      "abcdefg2".repeat(20_000) + "_9",
      "abcd ".repeat(40_000) + "9",
      "a ".repeat(100_000) + "9",
      "JBSW Y3DP ".repeat(20_000) + "!",
      "jbsw-".repeat(40_000) + "9",
    ]) {
      const from = performance.now();
      twoFactorKeys(text);
      maskKeys(text);
      showsKey(text);
      expect(performance.now() - from, text.slice(0, 20)).toBeLessThan(2000);
    }
  });

  it("leaves ordinary words and numbers alone", () => {
    for (const text of [
      "internationalization and localization",
      "this that with from over",
      "Order 2026-1234-5678",
      "Read the TERMS and CONDITIONS carefully",
      "abcdefghijklmnopqrstuvwxyz",
      "I need 2345 more from them this week and that is all",
      "We have 24 chairs with 3 more from last year",
    ]) {
      expect(twoFactorKeys(text), text).toEqual([]);
      expect(maskKeys(text)).toBe(text);
    }
  });
});

it("a picture covers keys, not sentences whose words have four letters", () => {
  for (const key of [
    "JBSW Y3DP EHPK 3PXP",
    "jbswy3dpehpk3pxp",
    "Key: JBSWYADPEHPKAPXP",
    "otpauth://totp/a?secret=x",
  ])
    expect(showsKey(key), key).toBe(true);
  for (const text of [
    "We know that this will take some time",
    "that this will take more time",
    "INTERNATIONAL",
  ])
    expect(showsKey(text), text).toBe(false);
});

it("gives a site back what it left, and nothing that is not that", () => {
  const cookies = [{ name: "a", value: "b", domain: ".example.com", path: "/" }];
  const own = { origin: "https://example.com", localStorage: [{ name: "x", value: "y" }] };
  expect(keepable({ site: "example.com", cookies, origins: [own, { origin: "file:///etc" }] })).toEqual({
    site: "example.com",
    cookies,
    origins: [own],
  });
  for (const nothing of [null, undefined, "x", {}, { site: "example.com" }, { site: "", cookies }])
    expect(keepable(nothing)).toBe(null);
});

it("opens a page past the error page of the one before, and gives up on anything else", async () => {
  const late =
    'page.goto: Navigation to "http://a.example/" is interrupted by another navigation to "chrome-error://chromewebdata/"';
  /** @param {string[]} errors */
  const opening = async (errors) => {
    let asked = 0;
    const answer = await pastTheErrorPage(async () => {
      const error = errors[asked++];
      if (error) throw new Error(error);
      return "opened";
    }, 1).catch((e) => e.message);
    return [answer, asked];
  };
  expect(await opening([])).toEqual(["opened", 1]);
  expect(await opening([late, late])).toEqual(["opened", 3]);
  expect(await opening([late, late, late, late])).toEqual([late, 3]);
  // The browser asked for the same address again by itself.
  const again = late.replace("chrome-error://chromewebdata/", "http://a.example/");
  expect(await opening([again])).toEqual(["opened", 2]);
  // Somewhere else is where the page went: that is said.
  const elsewhere = late.replace("chrome-error://chromewebdata/", "http://b.example/");
  expect(await opening([elsewhere])).toEqual([elsewhere, 1]);
  expect(await opening(["net::ERR_BLOCKED_BY_CLIENT"])).toEqual(["net::ERR_BLOCKED_BY_CLIENT", 1]);
});
