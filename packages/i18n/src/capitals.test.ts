import { describe, expect, it } from "vitest";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { locales } from "./index";

type Tree = { [key: string]: string | Tree };

const messages = join(__dirname, "..", "messages");
const folders = [
  "",
  ...readdirSync(messages, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? [e.name] : [])),
];

/** Said inside a sentence, or written small where the language writes it so (the days of the week). */
const SMALL = [
  /^automations\.weekdays\./,
  /^automations\.history\.errors\./,
  /^audit\.areas\./,
  /^audit\.actors\.system$/,
  /^options\.units\.\w+\.open$/,
];

function* texts(tree: Tree, prefix = ""): Generator<[string, string]> {
  for (const [key, value] of Object.entries(tree)) {
    if (typeof value === "string") yield [prefix + key, value];
    else yield* texts(value, `${prefix}${key}.`);
  }
}

const read = (folder: string, locale: string) => {
  try {
    return new Map(texts(JSON.parse(readFileSync(join(messages, folder, `${locale}.json`), "utf8")) as Tree));
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === "ENOENT") return null;
    throw e;
  }
};

/** The first word, when the text begins with a letter. */
const first = (text: string) => /^\p{L}[\p{L}\p{M}]*/u.exec(text)?.[0] ?? "";

describe("a text that begins with a capital in English begins with one in every language", () => {
  // A name written small whatever the place ("gVisor", "https", "iPhone") is in the English text too, here with
  // what some languages add to it.
  it.each(locales.filter((l) => l !== "en"))("%s", (locale) => {
    const small = folders.flatMap((folder) => {
      const [english, translated] = [read(folder, "en"), read(folder, locale)];
      if (!english || !translated) return [];
      return [...translated].flatMap(([key, text]) => {
        const source = english.get(key) ?? "";
        const word = first(text);
        const wrong =
          /^\p{Lu}/u.test(source) &&
          /^\p{Ll}/u.test(word) &&
          // Georgian has no capitals at the start of a sentence.
          !/^\p{Script=Georgian}/u.test(word) &&
          !(source.match(/\p{L}{2,}/gu) ?? []).some((name) =>
            name.length > 2 ? word.startsWith(name) : word === name,
          ) &&
          !SMALL.some((s) => s.test(key));
        return wrong ? [`${folder}/${key}: ${text.slice(0, 60)}`] : [];
      });
    });
    expect(small).toEqual([]);
  });
});
