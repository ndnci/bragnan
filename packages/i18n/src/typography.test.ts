// cspell:ignore L’adresse adresse Ouvrez Բարև Ջնջել Откройте Память Файлы Відкрити пам ять och
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { locales } from "./index";
import { typography } from "./typography";

type Tree = { [k: string]: string | Tree };

const FOLDERS = ["", "mobile", "extension", "demo", "../../../crates/notify/messages"];

function load(folder: string, locale: string): Map<string, string> {
  const out = new Map<string, string>();
  const walk = (tree: Tree, prefix: string) => {
    for (const [k, v] of Object.entries(tree))
      if (typeof v === "string") out.set(prefix + k, v);
      else walk(v, `${prefix}${k}.`);
  };
  walk(
    JSON.parse(readFileSync(join(__dirname, "..", "messages", folder, `${locale}.json`), "utf8")) as Tree,
    "",
  );
  return out;
}

describe("the signs of a language", () => {
  it("follow the rules of French", () => {
    expect(typography("fr", 'L\'adresse : "a" ?')).toBe('L’adresse\u00a0: "a"\u00a0?');
    expect(typography("fr", "Ouvrez “Aide” !")).toBe("Ouvrez «\u00a0Aide\u00a0»\u00a0!");
    expect(typography("fr", "{n, number, ::currency/EUR}, https://exemple.fr")).toBe(
      "{n, number, ::currency/EUR}, https://exemple.fr",
    );
  });

  it("end an Armenian sentence with its own stop", () => {
    expect(typography("hy", "Բարև:", "Hello.")).toBe("Բարև։");
    expect(typography("hy", "Ջնջել: {part}", "Delete: {part}")).toBe("Ջնջել: {part}");
  });

  it("quote with the marks of the language", () => {
    expect(typography("ru", 'Откройте “Память” и "Файлы".')).toBe("Откройте «Память» и «Файлы».");
    expect(typography("uk", "«Відкрити “{name}”»")).toBe("«Відкрити “{name}”»");
    expect(typography("uk", "пам'ять")).toBe("пам’ять");
    expect(typography("ka", "„{name}”")).toBe("„{name}“");
    expect(typography("sv", "“{name}” och ”{other}”")).toBe("”{name}” och ”{other}”");
    expect(typography("de", "„{name}“")).toBe("„{name}“");
  });

  // A text that says where to go names the screen as its menu does, never in English.
  for (const locale of locales.filter((l) => l !== "en"))
    it(`name the screens as the menus of ${locale} do`, () => {
      const here = load("", locale).get("menu.items.account.title") ?? "";
      const english = FOLDERS.flatMap((folder) =>
        [...load(folder, locale)]
          .filter(([, text]) => text.includes("My Bragnan"))
          .map(([key]) => `${folder} ${key}`),
      );
      expect(here).not.toBe("My Bragnan");
      expect(english).toEqual([]);
    });

  // After a change: node scripts/translate.mjs --typography
  for (const locale of locales.filter((l) => l !== "en"))
    it(`are right in every text of ${locale}`, () => {
      const wrong = FOLDERS.flatMap((folder) => {
        const english = load(folder, "en");
        return [...load(folder, locale)]
          .filter(([key, text]) => typography(locale, text, english.get(key)) !== text)
          .map(([key]) => `${folder} ${key}`);
      });
      expect(wrong).toEqual([]);
    });
});
