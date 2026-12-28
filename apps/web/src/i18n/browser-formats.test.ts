// Sample dates in other languages, on purpose. cspell:ignore décembre
import { afterEach, describe, expect, it, vi } from "vitest";
import { missingFormats } from "./browser-formats";

describe("formats missing from the browser", () => {
  const { NumberFormat, DateTimeFormat, RelativeTimeFormat, ListFormat, DisplayNames, PluralRules } = Intl;
  const native = { NumberFormat, DateTimeFormat, RelativeTimeFormat, ListFormat, DisplayNames, PluralRules };
  afterEach(() => {
    Object.assign(Intl, native);
    vi.resetModules();
  });

  it("asks for nothing when the browser knows the language", () => {
    expect(missingFormats("en")).toBeUndefined();
    expect(missingFormats("ru")).toBeUndefined();
  });

  it("brings numbers and dates to a browser that writes them in English, and leaves the others alone", async () => {
    // Chromium's answer to a language it has no data for.
    Intl.NumberFormat = new Proxy(native.NumberFormat, {
      construct: (target, [, options]) => new target("en", options as Intl.NumberFormatOptions),
    });
    const { missingFormats: fresh, prepareFormats } = await import("./browser-formats");
    prepareFormats();
    // Kept by next-intl before the language is chosen.
    const Kept = Intl.DateTimeFormat;
    await fresh("ka");
    const day = (locale: string) =>
      new Intl.DateTimeFormat(locale, { month: "long", timeZone: "UTC" }).format(new Date("2026-12-19"));
    expect(day("ka")).toBe("დეკემბერი"); // cspell:disable-line
    expect(day("fr")).toBe("décembre");
    const kept = new Kept("ka", { month: "long", timeZone: "UTC" });
    expect(kept.format(new Date("2026-12-19"))).toBe("დეკემბერი"); // cspell:disable-line
  });

  it.each(["az", "hy", "ka"])("brings the rest too: %s", async (locale) => {
    // Node knows these languages: what FormatJS writes is compared with it.
    const write = () => ({
      ago: new Intl.RelativeTimeFormat(locale).format(-2, "hour"),
      list: new Intl.ListFormat(locale).format(["A", "B", "C"]),
      language: new Intl.DisplayNames(locale, { type: "language" }).of("fr"),
      plurals: [0, 1, 2, 5].map((n) => new Intl.PluralRules(locale).select(n)),
    });
    const right = write();
    const inEnglish = (target: object) =>
      new Proxy(target, {
        construct: (of, [, options]) => new (of as new (...a: unknown[]) => object)("en", options),
      });
    Object.assign(
      Intl,
      Object.fromEntries(Object.entries(native).map(([name, format]) => [name, inEnglish(format)])),
    );
    expect(write().ago).toBe("2 hours ago");
    const { missingFormats: fresh } = await import("./browser-formats");
    await fresh(locale);
    expect(write()).toEqual(right);
  });
});
