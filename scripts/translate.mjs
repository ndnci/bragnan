#!/usr/bin/env node
// make translate: writes the texts missing from the catalogs of the other languages, with translify
// (https://github.com/ndnci/translify) and a model of OpenRouter. Only texts of the interface leave
// this computer. A text already translated is kept: delete it to have it written again. The new texts
// are then read once more with the wording Bragnan uses in that language (packages/i18n/wording.json).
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
  desktop: "packages/i18n/messages/desktop",
  demo: "packages/i18n/messages/demo",
  server: "crates/notify/messages",
};
const KEY = "OPENROUTER_TRANSLATION_API_KEY";
const MODEL = "deepseek/deepseek-v4-flash";
const WORDING = JSON.parse(readFileSync(join(ROOT, "packages/i18n/wording.json"), "utf8"));
const CONFIG = `translations:
  default_language: en
  files:
    - messages/*.json
ai:
  provider: openrouter
  model: ${MODEL}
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

/** The texts of a catalog, by path. */
function texts(value, path = "", out = {}) {
  for (const [k, v] of Object.entries(value ?? {})) {
    if (typeof v === "string") out[`${path}${k}`] = v;
    else if (v !== null && typeof v === "object") texts(v, `${path}${k}.`, out);
  }
  return out;
}

function put(value, path, text) {
  const keys = path.split(".");
  const last = keys.pop();
  keys.reduce((o, k) => o[k], value)[last] = text;
}

/** The values a text fills in and its tags: a corrected text must keep exactly the same ones. */
const marks = (text) => JSON.stringify((text.match(/\{\s*\$?\w+|<\/?\w+>/g) ?? []).sort());

/** Gives the new texts the register and the words the rest of the interface has. */
async function reread(code, english, before, translated) {
  const known = texts(before);
  const source = texts(english);
  const fresh = Object.entries(texts(translated)).filter(([k]) => k in source && !(k in known));
  let changed = 0;
  for (let i = 0; i < fresh.length; i += 40) {
    const batch = Object.fromEntries(
      fresh.slice(i, i + 40).map(([k, v]) => [k, { english: source[k], translation: v }]),
    );
    let answer = {};
    try {
      const res = await fetch("https://openrouter.ai/api/v1/chat/completions", {
        method: "POST",
        // A connection that says nothing any more must not hold the other languages up.
        signal: AbortSignal.timeout(180_000),
        headers: { authorization: `Bearer ${env[KEY]}`, "content-type": "application/json" },
        body: JSON.stringify({
          model: MODEL,
          temperature: 0,
          response_format: { type: "json_object" },
          messages: [
            {
              role: "system",
              content:
                `You proofread the ${code} translation of an app's interface. Rules for this language: ${WORDING[code]} ` +
                "Correct a translation that breaks these rules, says something else than the English, or is not " +
                "what a native speaker would write; adjust gender and agreement. Keep the others as they are. " +
                "Never change what is between braces or the tags. The name Bragnan keeps its Latin letters in every " +
                "language, also where the translation spelled it out. Answer with one JSON object: " +
                "each key with its final translation as a string.",
            },
            { role: "user", content: JSON.stringify(batch) },
          ],
        }),
      });
      if (!res.ok) throw new Error(String(res.status));
      answer = JSON.parse((await res.json()).choices[0].message.content);
    } catch (e) {
      // The translations are there all the same.
      console.warn(`${code}: ${Object.keys(batch).length} new texts were not proofread (${e.message})`);
    }
    for (const [k, { translation }] of Object.entries(batch)) {
      const text = answer[k];
      if (typeof text !== "string" || !text.trim() || text === translation) continue;
      if (marks(text) !== marks(translation)) continue;
      put(translated, k, text);
      changed += 1;
    }
  }
  console.log(`${code}: ${changed} of ${fresh.length} new texts corrected`);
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
      await reread(code, toObjects(english), before, translated);
      const done = join(ROOT, dir, `${code}.json`);
      write(done, likeEnglish(english, translated));
      execFileSync("pnpm", ["exec", "prettier", "--write", done], { cwd: ROOT, stdio: "ignore" });
    }
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
console.log("Read the new texts, then: pnpm --filter @bragnan/i18n test");
