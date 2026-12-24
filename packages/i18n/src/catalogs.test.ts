import { parse, TYPE, type MessageFormatElement } from "@formatjs/icu-messageformat-parser";
import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { direction, localeNames, locales, negotiateLocale } from "./index";
import { withLimits } from "./limits";

type Tree = { [k: string]: string | Tree };

function load(locale: string, app = ""): Tree {
  const path = join(__dirname, "..", "messages", app, `${locale}.json`);
  return withLimits(JSON.parse(readFileSync(path, "utf8")) as Tree, locale);
}

function flatten(tree: Tree, prefix = ""): Map<string, string> {
  const out = new Map<string, string>();
  for (const [k, v] of Object.entries(tree)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (typeof v === "string") out.set(key, v);
    else for (const [kk, vv] of flatten(v, key)) out.set(kk, vv);
  }
  return out;
}

/** The values a text asks for, once each: a language may need one in more of its plural forms. */
function values(text: string): string[] {
  const found = new Set<string>();
  const walk = (parts: MessageFormatElement[]) => {
    for (const part of parts) {
      if (part.type === TYPE.literal || part.type === TYPE.pound) continue;
      found.add(part.value);
      if (part.type === TYPE.tag) walk(part.children);
      if (part.type === TYPE.plural || part.type === TYPE.select)
        for (const option of Object.values(part.options)) walk(option.value);
    }
  };
  walk(parse(text));
  return [...found].sort();
}

/**
 * The forms a count takes in a language, for the numbers people see here: Russian has three, Arabic
 * five. What some languages keep for zero or for millions reads well without them.
 */
function forms(locale: string): string[] {
  const rules = new Intl.PluralRules(locale);
  const used = new Set(Array.from({ length: 1000 }, (_, i) => rules.select(i + 1)));
  return [...used].filter((form) => form !== "other");
}

/** The texts that vary with a count, and lack one of the forms their language needs. */
function incomplete(locale: string, catalog: Map<string, string>): string[] {
  const needed = forms(locale);
  const lacking = (parts: MessageFormatElement[]): boolean =>
    parts.some((part) => {
      if (part.type === TYPE.tag) return lacking(part.children);
      if (part.type !== TYPE.plural && part.type !== TYPE.select) return false;
      const given = Object.keys(part.options);
      // A text whose words do not change with the count only has `other`.
      const varies = part.type === TYPE.plural && given.some((g) => g !== "other" && !g.startsWith("="));
      return (
        (varies && needed.some((form) => !given.includes(form))) ||
        Object.values(part.options).some((option) => lacking(option.value))
      );
    });
  return [...catalog].filter(([, text]) => lacking(parse(text))).map(([key]) => key);
}

describe("counts", () => {
  for (const locale of locales) {
    it(`have every form ${locale} needs`, () => {
      for (const app of ["", "mobile", "extension", "desktop", "demo"])
        expect(incomplete(locale, flatten(load(locale, app))), app || "web").toEqual([]);
    });
  }
});

for (const app of ["mobile", "extension", "desktop", "demo"]) {
  describe(`${app} catalogs`, () => {
    const reference = flatten(load("en", app));
    for (const locale of locales) {
      it(`${locale} has exactly the English keys, non-empty values and the same placeholders`, () => {
        const cat = flatten(load(locale, app));
        expect([...cat.keys()].sort()).toEqual([...reference.keys()].sort());
        for (const [key, value] of cat) {
          expect(value.trim(), `${locale}:${key}`).not.toBe("");
          expect(values(value), `${locale}:${key}`).toEqual(values(reference.get(key) ?? ""));
        }
      });
    }
  });
}

describe("the views of an answer", () => {
  for (const locale of locales) {
    it(`${locale} says the same on the phone as on the web`, () => {
      const of = (app?: string) => (load(locale, app) as { views: unknown }).views;
      expect(of("mobile")).toEqual(of());
    });
  }
});

describe("translation catalogs", () => {
  const reference = flatten(load("en"));

  for (const locale of locales) {
    it(`${locale} has exactly the English keys, non-empty values and the same placeholders`, () => {
      const cat = flatten(load(locale));
      expect([...cat.keys()].sort()).toEqual([...reference.keys()].sort());
      for (const [key, value] of cat) {
        expect(value.trim(), `${locale}:${key}`).not.toBe("");
        expect(values(value), `${locale}:${key}`).toEqual(values(reference.get(key) ?? ""));
      }
    });
  }

  it("writes the name the same everywhere: never spelled out in another alphabet", () => {
    for (const app of ["", "mobile", "extension", "desktop"]) {
      const named = [...flatten(load("en", app))].filter(([, text]) => text.includes("Bragnan"));
      for (const locale of locales) {
        const cat = flatten(load(locale, app));
        const without = named.map(([key]) => key).filter((key) => !cat.get(key)?.includes("Bragnan"));
        // One sentence goes without it in French.
        expect(
          without.filter((key) => key !== "memory.topics.none"),
          `${locale} ${app}`,
        ).toEqual([]);
      }
    }
  });

  it("keeps the exact tagline in every locale", () => {
    for (const locale of locales) {
      expect(flatten(load(locale)).get("app.tagline")).toBe("Not another chatbot. Your own intelligence.");
    }
  });
});

describe("languages", () => {
  it("are the ones of the server, in the same order", () => {
    const rust = readFileSync(
      join(__dirname, "..", "..", "..", "crates", "core", "src", "locale.rs"),
      "utf8",
    );
    const list = rust.slice(rust.indexOf("pub const LOCALES"), rust.indexOf("];"));
    expect([...list.matchAll(/\("([a-z]{2})", "/g)].map((m) => m[1])).toEqual([...locales]);
  });

  it("have a name of their own and a direction", () => {
    expect(new Set(Object.values(localeNames)).size).toBe(locales.length);
    expect(locales.filter((l) => direction(l) === "rtl")).toEqual(["ar"]);
  });
});

describe("negotiateLocale", () => {
  it("picks the best supported language", () => {
    expect(negotiateLocale("fr-FR,fr;q=0.9,en;q=0.8")).toBe("fr");
    expect(negotiateLocale("pt-BR,de;q=0.5")).toBe("pt");
    expect(negotiateLocale("pl,de;q=0.5")).toBe("de");
    expect(negotiateLocale("no,en;q=0.5")).toBe("nb");
    expect(negotiateLocale("zh-Hant-TW")).toBe("zh");
    expect(negotiateLocale("pl")).toBe("en");
    expect(negotiateLocale(undefined)).toBe("en");
  });
});
