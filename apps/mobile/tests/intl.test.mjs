// cspell:ignore jours
// The phone's engine has neither Intl.PluralRules nor Intl.RelativeTimeFormat, and Node has both: a
// text that needs them passes every other test and shows its key on a phone. Here they are taken
// away first, then src/intl.ts has to bring them back for each language of the app.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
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
  for (const name of ["PluralRules", "RelativeTimeFormat", "Locale"]) delete Intl[name];
  for (const path of loaded) await import(pathToFileURL(require.resolve(path)).href);
});

test("plurals and relative dates in every language of the app", () => {
  assert.ok(locales.length > 1);
  for (const locale of locales) {
    assert.equal(new Intl.PluralRules(locale).resolvedOptions().locale, locale);
    assert.equal(new Intl.RelativeTimeFormat(locale).resolvedOptions().locale, locale);
  }
});

test("they follow the rules of the language", () => {
  const forms = (locale, ...counts) => counts.map((n) => new Intl.PluralRules(locale).select(n));
  assert.deepEqual(forms("fr", 0, 1, 2), ["one", "one", "other"]);
  assert.deepEqual(forms("ru", 1, 2, 5), ["one", "few", "many"]);
  assert.deepEqual(forms("ar", 0, 1, 2), ["zero", "one", "two"]);
  assert.equal(new Intl.RelativeTimeFormat("fr").format(-3, "day"), "il y a 3 jours");
});
