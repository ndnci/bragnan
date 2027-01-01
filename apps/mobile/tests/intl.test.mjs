// cspell:ignore jours Porto Lisbonne Évora
// The phone's engine has neither Intl.PluralRules, Intl.RelativeTimeFormat nor Intl.ListFormat, and Node
// has them all: what needs them passes every other test, then shows a key or stops the screen on a
// phone. Here they are taken away first, then src/intl.ts has to bring them back for each language.
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { before, test } from "node:test";
import { pathToFileURL } from "node:url";

const require = createRequire(import.meta.url);
const locales = readdirSync(new URL("../../../packages/i18n/messages/mobile", import.meta.url)).map((f) =>
  f.replace(".json", ""),
);
const loaded = [
  ...readFileSync(new URL("../src/intl.ts", import.meta.url), "utf8").matchAll(/^import "([^"]+)";$/gm),
].map((m) => m[1]);

before(async () => {
  for (const name of ["PluralRules", "RelativeTimeFormat", "ListFormat", "Locale"]) delete Intl[name];
  for (const path of loaded) await import(pathToFileURL(require.resolve(path)).href);
});

test("plurals, relative dates and lists in every language of the app", () => {
  assert.ok(locales.length > 1);
  for (const locale of locales) {
    assert.equal(new Intl.PluralRules(locale).resolvedOptions().locale, locale);
    assert.equal(new Intl.RelativeTimeFormat(locale).resolvedOptions().locale, locale);
    assert.equal(new Intl.ListFormat(locale).resolvedOptions().locale, locale);
  }
});

test("they follow the rules of the language", () => {
  const forms = (locale, ...counts) => counts.map((n) => new Intl.PluralRules(locale).select(n));
  assert.deepEqual(forms("fr", 0, 1, 2), ["one", "one", "other"]);
  assert.deepEqual(forms("ru", 1, 2, 5), ["one", "few", "many"]);
  assert.deepEqual(forms("ar", 0, 1, 2), ["zero", "one", "two"]);
  assert.equal(new Intl.RelativeTimeFormat("fr").format(-3, "day"), "il y a 3 jours");
  const list = new Intl.ListFormat("fr", { type: "conjunction" });
  assert.equal(list.format(["Porto", "Lisbonne", "Évora"]), "Porto, Lisbonne et Évora");
});

// What Hermes has on both systems, and what some phones lack, whose callers do without it.
const ENGINE = ["NumberFormat", "DateTimeFormat", "Collator"];
const DONE_WITHOUT = { DisplayNames: /\btry \{[^}]*$/, supportedValuesOf: /typeof Intl\.supportedValuesOf/ };

test("the app uses no part of Intl that a phone lacks", () => {
  const brought = [
    ...readFileSync(new URL("../src/intl.ts", import.meta.url), "utf8").matchAll(/intl-(\w+)\/polyfill/g),
  ].map((m) => m[1]);
  const { dependencies } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
  const packages = Object.keys(dependencies)
    .filter((name) => name.startsWith("@bragnan/"))
    .map((name) => `../../../packages/${name.slice("@bragnan/".length)}/src/`);
  assert.ok(packages.length > 5);
  const missing = [];
  for (const folder of ["../src/", "../app/", ...packages]) {
    const root = new URL(folder, import.meta.url);
    if (!existsSync(root)) continue;
    for (const file of readdirSync(root, { recursive: true })) {
      if (!/\.tsx?$/.test(file) || /\.test\.tsx?$/.test(file)) continue;
      // Without the comments, which may speak of anything, nor the types, which are gone when it runs.
      const code = readFileSync(new URL(file, root), "utf8").replace(/\/\*[\s\S]*?\*\/|(?<!:)\/\/.*$/gm, "");
      for (const use of code.matchAll(/\bIntl\.(\w+)/g)) {
        const part = use[1];
        if (ENGINE.some((known) => part.startsWith(known)) || brought.includes(part.toLowerCase())) continue;
        if (!DONE_WITHOUT[part]?.test(code.slice(Math.max(0, use.index - 200), use.index + 30)))
          missing.push(`${folder}${file}: Intl.${part}`);
      }
    }
  }
  assert.deepEqual(missing, []);
});
