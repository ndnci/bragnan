// cspell:ignore Allemagne Allemand
import licenses from "@bragnan/reference/licenses.json";
import { locales } from "@bragnan/i18n";
import { describe, expect, it } from "vitest";
import { cleanExtension, EXTENSIONS } from "./extensions";
import { COMMON_LICENSES, LICENSE_KINDS, licenseUrl } from "./licenses";
import { optionsOf } from "./options";
import { countryOptions, currencyOptions, languageOptions, regionOptions } from "./reference";

const groups = { common: "Most used", others: "All the others" };

describe("lists of known values", () => {
  it("has every currency once, the usual ones first, under its name", () => {
    const data = currencyOptions("EUR", "en", groups);
    const all = optionsOf(data);
    expect(all.length).toBe(155);
    expect(new Set(all.map((o) => o.value)).size).toBe(all.length);
    expect(all[0]).toMatchObject({ value: "EUR", label: "Euro", hint: "EUR · €" });
  });

  it("keeps one that is no longer used where it is already chosen", () => {
    expect(optionsOf(currencyOptions("BGN", "en", groups)).some((o) => o.value === "BGN")).toBe(true);
    expect(optionsOf(currencyOptions(null, "en", groups)).some((o) => o.value === "BGN")).toBe(false);
  });

  it("names countries in the language being read, found by their English name too", () => {
    const all = countryOptions(null, "fr");
    expect(all.length).toBe(249);
    expect(all.find((o) => o.value === "DE")).toMatchObject({ label: "Allemagne", keywords: "Germany" });
  });

  it("names languages in the one being read, found by their own name too", () => {
    const all = languageOptions("fr");
    expect(all.length).toBe(183);
    expect(all.find((o) => o.value === "de")).toMatchObject({ label: "Allemand", hint: "Deutsch" });
    for (const l of locales)
      expect(
        languageOptions(l).every((o) => o.label && o.label !== o.value),
        l,
      ).toBe(true);
  });

  it("never throws in any language of the app", () => {
    for (const l of locales) {
      expect(
        countryOptions(null, l).every((o) => o.label),
        l,
      ).toBe(true);
      expect(
        optionsOf(currencyOptions(null, l, groups)).every((o) => o.label),
        l,
      ).toBe(true);
    }
  });

  it("has every license, sorted by what it allows", () => {
    const ids = new Set(licenses.licenses.map((l) => l.id));
    expect(ids.size).toBe(licenses.licenses.length);
    expect(ids.size).toBeGreaterThan(700);
    expect(licenses.licenses.filter((l) => !(LICENSE_KINDS as readonly string[]).includes(l.kind))).toEqual(
      [],
    );
    expect(Object.keys(COMMON_LICENSES).filter((id) => !ids.has(id))).toEqual([]);
    expect(licenseUrl("MIT")).toBe("https://spdx.org/licenses/MIT.html");
  });

  it("names the regions of S3, and reads extensions as people write them", () => {
    expect(regionOptions.find((r) => r.value === "eu-west-3")?.hint).toBe("Europe (Paris)");
    expect(cleanExtension(" .PDF ")).toBe("pdf");
    const all: string[] = Object.values(EXTENSIONS).flat();
    expect(new Set(all).size).toBe(all.length);
  });
});
