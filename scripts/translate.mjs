#!/usr/bin/env node
// make translate: writes the texts missing from the catalogs of the other languages, with translify
// (https://github.com/ndnci/translify) and the model of translation-model.mjs. Only texts of the interface leave
// this computer. A text already translated is kept: delete it to have it written again. The new texts
// are then read once more with the wording Bragnan uses in that language (packages/i18n/wording.json).
//   node scripts/translate.mjs [locale…]
// With --review, nothing is translated: every text already there is read again with that wording, and what should
// change is written in a file for each language (key, English, now, proposed), to be read by a person. --apply
// writes the lines left in such a file into the catalogs.
//   node scripts/translate.mjs --review <folder> [locale…]
//   node scripts/translate.mjs --apply <folder> [locale…]
// Every text written here has the signs of its language (packages/i18n/src/typography.ts); --typography gives them to those already there.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { typography } from "../packages/i18n/src/typography.ts";
import { BASE_URL, KEY, MODEL, NO_KEY, complete, translationKey } from "./translation-model.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const CATALOGS = {
  web: "packages/i18n/messages",
  mobile: "packages/i18n/messages/mobile",
  extension: "packages/i18n/messages/extension",
  desktop: "packages/i18n/messages/desktop",
  demo: "packages/i18n/messages/demo",
  server: "crates/notify/messages",
  packs: "crates/agent/packs/messages",
  steps: "crates/agent/messages",
  starts: "crates/pages/messages",
};
const WORDING = JSON.parse(readFileSync(join(ROOT, "packages/i18n/wording.json"), "utf8"));
/** What the texts of a catalog are, when their keys and their English do not say it. */
// cspell:ignore lue tâches consultées
const ABOUT = {
  steps:
    "Each text is one line in the log of a request: what the assistant just did, or how it went. Nobody is named: never " +
    "write it as if the reader did it, nor with he, she or it. Use one same impersonal form for all of them, the one a log " +
    "has in this language (in French “Page web lue.”, “2 tâches consultées.”, not “A lu une page” nor “Lecture d’une " +
    "page”). A table holds rows of data. A helper is another assistant that does a part of the request. A form such as " +
    "“result(s)” stays short. ",
};
const CONFIG = `translations:
  default_language: en
  files:
    - messages/*.json
ai:
  base_url: ${BASE_URL}
  model: ${MODEL}
  api_key_env: ${KEY}
  verify: true
  temperature: 0
  wait_on_rate_limit: true
  extra_body:
    reasoning_effort: none
`;

const locales = [
  ...readFileSync(join(ROOT, "crates/core/src/locale.rs"), "utf8").matchAll(/^ {4}\("([a-z]{2})", "/gm),
]
  .map((m) => m[1])
  .filter((code) => code !== "en");
const asked = process.argv.slice(2);
const mode = ["--review", "--apply", "--typography"].includes(asked[0]) ? asked.shift() : null;
const folder = mode && mode !== "--typography" ? asked.shift() : null;
if (mode && mode !== "--typography" && !folder) {
  console.error(`${mode} needs a folder.`);
  process.exit(1);
}
const unknown = asked.filter((code) => !locales.includes(code));
if (unknown.length > 0) {
  console.error(`Not a language of Bragnan: ${unknown.join(", ")}. It has: ${locales.join(", ")}.`);
  process.exit(1);
}

const key = translationKey();
if (!key && (!mode || mode === "--review")) {
  console.error(NO_KEY);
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

/** What the questions to the model cost, in dollars. */
let spent = 0;

/** Writes a catalog: the keys as in English, the signs of the language. */
function writeCatalog(dir, code, value) {
  const english = read(join(ROOT, dir, "en.json"));
  const source = texts(toObjects(english));
  for (const [key, text] of Object.entries(texts(value)))
    put(value, key, typography(code, text, source[key]));
  const path = join(ROOT, dir, `${code}.json`);
  write(path, likeEnglish(english, value));
  execFileSync("pnpm", ["exec", "prettier", "--write", path], { cwd: ROOT, stdio: "ignore" });
}

/** One question to the model, whose answer is a JSON object. */
async function ask(system, content, reasoning = true) {
  const answer = await complete(key, {
    response_format: { type: "json_object" },
    ...(reasoning ? {} : { reasoning: { enabled: false } }),
    messages: [
      { role: "system", content: system },
      { role: "user", content: JSON.stringify(content) },
    ],
  });
  spent += answer.usage?.cost ?? 0;
  return JSON.parse(answer.choices[0].message.content);
}

/** What should change among some texts of a language; it is asked again when the answer does not come. */
async function proposals(code, batch, source) {
  const content = Object.fromEntries(batch.map(([k, v]) => [k, { english: source[k], translation: v }]));
  for (let tries = 1; tries <= 3; tries++) {
    try {
      const answer = await ask(
        `You proofread the ${code} translation of an app's interface. Rules for this language: ${WORDING[code]} ` +
          "Look for translations that break these rules, say something else than the English, take a word in its " +
          "wrong sense, were left in English, or are not what a native speaker would write. Leave alone what is " +
          "right: a matter of taste is not a mistake. Never change what is between braces, the tags, commands, or " +
          "the name Bragnan. The key says where the text is. Answer with one JSON object that holds only the keys " +
          "to correct, each with its corrected translation as a string; {} when all is right.",
        content,
        false,
      );
      return batch
        .filter(([k, v]) => typeof answer[k] === "string" && answer[k].trim() && answer[k] !== v)
        .filter(([k, v]) => marks(answer[k]) === marks(v))
        .map(([k, v]) => ({ key: k, english: source[k], now: v, proposed: answer[k] }));
    } catch (e) {
      if (tries === 3) console.warn(`${code}: ${batch.length} texts were not read (${e.message})`);
    }
  }
  return [];
}

/** Reads every text of a language again, and writes what should change: nothing is changed here. */
async function review(code) {
  const batches = [];
  for (const [catalog, dir] of Object.entries(CATALOGS)) {
    const source = texts(toObjects(read(join(ROOT, dir, "en.json"))));
    const all = Object.entries(texts(toObjects(read(join(ROOT, dir, `${code}.json`))))).filter(
      ([k]) => source[k],
    );
    for (let i = 0; i < all.length; i += 60) batches.push({ catalog, source, batch: all.slice(i, i + 60) });
  }
  const lines = [];
  // Sixteen questions at a time: one after the other would take an hour for a language.
  const reader = async () => {
    for (let job = batches.shift(); job; job = batches.shift()) {
      const found = await proposals(code, job.batch, job.source);
      lines.push(...found.map((l) => ({ catalog: job.catalog, ...l })));
    }
  };
  await Promise.all(Array.from({ length: 16 }, reader));
  mkdirSync(folder, { recursive: true });
  write(join(folder, `${code}.json`), lines);
  console.log(`${code}: ${lines.length} texts to look at, $${spent.toFixed(3)} spent so far`);
}

/** Writes the lines a person left in the file of a language. */
function apply(code) {
  const lines = JSON.parse(readFileSync(join(folder, `${code}.json`), "utf8"));
  let written = 0;
  for (const [catalog, dir] of Object.entries(CATALOGS)) {
    const mine = lines.filter((l) => l.catalog === catalog);
    if (mine.length === 0) continue;
    const value = toObjects(read(join(ROOT, dir, `${code}.json`)));
    const now = texts(value);
    for (const { key, now: before, proposed } of mine) {
      if (before !== null && now[key] !== before) continue; // It changed since it was read.
      put(value, key, proposed);
      written += 1;
    }
    writeCatalog(dir, code, value);
  }
  console.log(`${code}: ${written} texts written`);
}

/** Gives the new texts the register and the words the rest of the interface has. */
async function reread(code, english, before, translated, about = "") {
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
      answer = await ask(
        `You proofread the ${code} translation of an app's interface. Rules for this language: ${WORDING[code]} ${about}` +
          "Correct a translation that breaks these rules, says something else than the English, or is not " +
          "what a native speaker would write; adjust gender and agreement. Keep the others as they are. " +
          "Never change what is between braces or the tags. The name Bragnan keeps its Latin letters in every " +
          "language, also where the translation spelled it out. Answer with one JSON object: " +
          "each key with its final translation as a string.",
        batch,
      );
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

if (mode) {
  for (const code of asked.length > 0 ? asked : locales) {
    if (mode === "--review") await review(code);
    else if (mode === "--apply") apply(code);
    else
      for (const dir of Object.values(CATALOGS))
        writeCatalog(dir, code, toObjects(read(join(ROOT, dir, `${code}.json`))));
  }
  process.exit(0);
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
      const args = ["--yes", "@ndnci/translify@2.2.0", "translate", "--locale", code, "--no-details"];
      execFileSync("npx", args, { cwd: work, env: { ...process.env, [KEY]: key }, stdio: "inherit" });
      const translated = read(join(messages, `${code}.json`));
      await reread(code, toObjects(english), before, translated, ABOUT[name]);
      writeCatalog(dir, code, translated);
    }
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
console.log("Read the new texts, then: pnpm --filter @bragnan/i18n test");
