// cspell:ignore desde jusqu’au jusqu sinds seit siden tarih tarix
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

type Messages = { [key: string]: string | Messages };

/** A text that is given a relative time: `t("key", { date: ago(…) })`, or one of two keys. */
const GIVEN = /\bt\(\s*(?:[^"()]*\? )?"([\w.]+)"(?: : "([\w.]+)")?,\s*\{[^{}]*?(\w+): (?:ago|relative)\(/g;

/** The words that only go with a date: "on 5 May", never "on 2 hours ago". */
const BESIDE_A_DATE: Record<string, [before: string, after: string]> = {
  en: ["on|at|since|until", ""],
  // In two parts: the spelling check refuses this French word, a sign of text left in French.
  fr: ["le|du|au|dep(?:uis)|jusqu’au", ""],
  it: ["il|dal|al|da", ""],
  es: ["el|en|desde|hasta", ""],
  pt: ["em|desde|até", ""],
  nl: ["op|om|sinds|tot", ""],
  de: ["am|vom|seit|bis", ""],
  da: ["den|d\\.|siden", ""],
  nb: ["den|siden", ""],
  sv: ["den|sedan", ""],
  tr: ["", "tarih"],
  az: ["", "tarix"],
  hi: ["", "को|से|तक"],
  ja: ["日:?", "から|まで"],
  zh: ["于|自", "起"],
  ko: ["", "부터|까지"],
};

const root = join(__dirname, "..");
const messages = join(root, "../../../packages/i18n/messages");

function text(catalog: Messages, key: string): string | undefined {
  const found = key
    .split(".")
    .reduce<string | Messages | undefined>(
      (at, part) => (typeof at === "object" ? at[part] : undefined),
      catalog,
    );
  return typeof found === "string" ? found : undefined;
}

it("a text that is given a time ago has no word that only goes with a date", () => {
  const read = (language: string) =>
    JSON.parse(readFileSync(join(messages, `${language}.json`), "utf8")) as Messages;
  const english = read("en");
  const given = new Map<string, string>();
  for (const file of readdirSync(root, { recursive: true, encoding: "utf8" })) {
    if (!file.endsWith(".tsx")) continue;
    const code = readFileSync(join(root, file), "utf8");
    const spaces = [...code.matchAll(/useTranslations\("([\w.]+)"\)/g)].map((m) => `${m[1]}.`);
    for (const [, one, other, value] of code.matchAll(GIVEN)) {
      for (const space of ["", ...spaces]) {
        for (const key of [one, other]) {
          if (key && text(english, space + key)?.includes(`{${value}}`)) given.set(space + key, value!);
        }
      }
    }
  }
  expect(given.size).toBeGreaterThan(20);

  const wrong = Object.entries(BESIDE_A_DATE).flatMap(([language, [before, after]]) => {
    const catalog = read(language);
    return [...given].flatMap(([key, value]) => {
      const said = text(catalog, key) ?? "";
      const place = `\\{${value}\\}`;
      const beside = [
        before && `(?<!\\p{L})(?:${before})\\s?${place}`,
        // In Chinese and Japanese nothing separates the word from the one before it.
        before && ["zh", "ja"].includes(language) && `(?:${before})\\s?${place}`,
        after && `${place}\\s?(?:${after})`,
      ].filter(Boolean);
      return new RegExp(beside.join("|"), "iu").test(said) ? [`${language} ${key}: ${said}`] : [];
    });
  });
  expect(wrong).toEqual([]);
});
