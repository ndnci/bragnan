#!/usr/bin/env node
// make translate: writes the texts missing from the catalogs of the other languages, with translify
// (https://github.com/ndnci/translify) and a model of OpenRouter. Only texts of the interface leave
// this computer. A text already translated is kept: delete it to have it written again.
//   node scripts/translate.mjs [locale…]
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const CATALOGS = {
  web: "packages/i18n/messages",
  mobile: "packages/i18n/messages/mobile",
  extension: "packages/i18n/messages/extension",
  demo: "packages/i18n/messages/demo",
  server: "crates/notify/messages",
};
const KEY = "OPENROUTER_TRANSLATION_API_KEY";
const CONFIG = `translations:
  default_language: en
  files:
    - messages/*.json
ai:
  provider: openrouter
  model: deepseek/deepseek-v4-flash
  api_key_env: ${KEY}
  verify: true
  temperature: 0
`;

const locales = [
  ...readFileSync(join(ROOT, "crates/core/src/locale.rs"), "utf8").matchAll(/^ {4}\("([a-z]{2})", "/gm),
]
  .map((m) => m[1])
  .filter((code) => code !== "en");
const asked = process.argv.slice(2);
const unknown = asked.filter((code) => !locales.includes(code));
if (unknown.length > 0) {
  console.error(`Not a language of Bragnan: ${unknown.join(", ")}. It has: ${locales.join(", ")}.`);
  process.exit(1);
}

const env = { ...process.env };
const dotenv = join(ROOT, ".env");
if (!env[KEY] && existsSync(dotenv)) {
  const line = readFileSync(dotenv, "utf8").match(new RegExp(`^${KEY}=(.*)$`, "m"));
  if (line) env[KEY] = line[1].trim().replace(/^["']|["']$/g, "");
}
if (!env[KEY]) {
  console.error(`Set ${KEY} (a key of https://openrouter.ai) in the environment or in .env.`);
  process.exit(1);
}

const read = (path) => (existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : {});
const write = (path, value) => writeFileSync(path, `${JSON.stringify(value, null, 2)}\n`);

/** translify reads objects only: a list becomes an object with numbered keys. */
function toObjects(value) {
  if (Array.isArray(value)) return Object.fromEntries(value.map((v, i) => [`__${i}`, toObjects(v)]));
  if (value === null || typeof value !== "object") return value;
  return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, toObjects(v)]));
}

/** The translation with the keys, the lists and the order of the English catalog. */
function likeEnglish(english, value) {
  if (Array.isArray(english)) return english.map((v, i) => likeEnglish(v, value?.[`__${i}`]));
  if (english === null || typeof english !== "object") return value;
  return Object.fromEntries(Object.entries(english).map(([k, v]) => [k, likeEnglish(v, value?.[k])]));
}

/** How many texts of the English catalog the translation lacks. */
function missing(english, value) {
  if (english === null || typeof english !== "object") return value === undefined ? 1 : 0;
  return Object.entries(english).reduce((sum, [k, v]) => sum + missing(v, value?.[k]), 0);
}

// One catalog at a time, each in a folder of its own: given several, translify writes the texts of
// the largest into all of them.
const work = mkdtempSync(join(tmpdir(), "bragnan-translate-"));
try {
  mkdirSync(join(work, ".translify"));
  writeFileSync(join(work, ".translify/config.yml"), CONFIG);
  for (const code of asked.length > 0 ? asked : locales) {
    for (const [name, dir] of Object.entries(CATALOGS)) {
      const english = read(join(ROOT, dir, "en.json"));
      const before = toObjects(read(join(ROOT, dir, `${code}.json`)));
      const count = missing(toObjects(english), before);
      if (count === 0) continue;
      console.log(`${code}, ${name}: ${count} missing`);
      const messages = join(work, "messages");
      rmSync(messages, { recursive: true, force: true });
      mkdirSync(messages);
      write(join(messages, "en.json"), toObjects(english));
      write(join(messages, `${code}.json`), before);
      const args = ["--yes", "@ndnci/translify@2.0.0", "translate", "--locale", code, "--no-details"];
      execFileSync("npx", args, { cwd: work, env, stdio: "inherit" });
      const translated = read(join(messages, `${code}.json`));
      const done = join(ROOT, dir, `${code}.json`);
      write(done, likeEnglish(english, translated));
      execFileSync("pnpm", ["exec", "prettier", "--write", done], { cwd: ROOT, stdio: "ignore" });
    }
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
console.log("Read the new texts, then: pnpm --filter @bragnan/i18n test");
