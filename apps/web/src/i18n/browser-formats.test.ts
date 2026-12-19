// Sample dates in other languages, on purpose. cspell:ignore décembre
import { afterEach, describe, expect, it, vi } from "vitest";
import { missingFormats } from "./browser-formats";

describe("formats missing from the browser", () => {
  const native = { NumberFormat: Intl.NumberFormat, DateTimeFormat: Intl.DateTimeFormat };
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
});
