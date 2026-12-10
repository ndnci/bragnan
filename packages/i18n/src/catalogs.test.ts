import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { locales, negotiateLocale } from "./index";

type Tree = { [k: string]: string | Tree };

function load(locale: string, app = ""): Tree {
  return JSON.parse(readFileSync(join(__dirname, "..", "messages", app, `${locale}.json`), "utf8")) as Tree;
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

const placeholders = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

for (const app of ["mobile", "extension"]) {
  describe(`${app} catalogs`, () => {
    const reference = flatten(load("en", app));
    for (const locale of locales) {
      it(`${locale} has exactly the English keys, non-empty values and the same placeholders`, () => {
        const cat = flatten(load(locale, app));
        expect([...cat.keys()].sort()).toEqual([...reference.keys()].sort());
        for (const [key, value] of cat) {
          expect(value.trim(), `${locale}:${key}`).not.toBe("");
          expect(placeholders(value), `${locale}:${key}`).toEqual(placeholders(reference.get(key) ?? ""));
        }
      });
    }
  });
}

describe("translation catalogs", () => {
  const reference = flatten(load("en"));

  for (const locale of locales) {
    it(`${locale} has exactly the English keys, non-empty values and the same placeholders`, () => {
      const cat = flatten(load(locale));
      expect([...cat.keys()].sort()).toEqual([...reference.keys()].sort());
      for (const [key, value] of cat) {
        expect(value.trim(), `${locale}:${key}`).not.toBe("");
        expect(placeholders(value), `${locale}:${key}`).toEqual(placeholders(reference.get(key) ?? ""));
      }
    });
  }

  it("keeps the exact tagline in every locale", () => {
    for (const locale of locales) {
      expect(flatten(load(locale)).get("app.tagline")).toBe("Not another chatbot. Your own intelligence.");
    }
  });
});

describe("negotiateLocale", () => {
  it("picks the best supported language", () => {
    expect(negotiateLocale("fr-FR,fr;q=0.9,en;q=0.8")).toBe("fr");
    expect(negotiateLocale("pt-BR,de;q=0.5")).toBe("de");
    expect(negotiateLocale("ja")).toBe("en");
    expect(negotiateLocale(undefined)).toBe("en");
  });
});
