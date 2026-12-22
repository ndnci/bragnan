#!/usr/bin/env node
// The README in the other languages of Bragnan: README.<code>.md, one section at a time, with the model
// that translates the interface. Each section keeps the mark of the English it was made from, so that
// only what changed is translated again. Commands and addresses never go to the model.
//
//   node scripts/translate-readme.mjs [locale…]   writes what is missing or behind
//   node scripts/translate-readme.mjs --check     says what is behind (CI): it asks nothing to anyone
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const KEY = "OPENROUTER_TRANSLATION_API_KEY";
const MODEL = "deepseek/deepseek-v4-flash";
const WORDING = JSON.parse(readFileSync(join(ROOT, "packages/i18n/wording.json"), "utf8"));

const names = new Map(
  [
    ...readFileSync(join(ROOT, "crates/core/src/locale.rs"), "utf8").matchAll(
      /^ {4}\("([a-z]{2})", "(.+)"\)/gm,
    ),
  ].map((m) => [m[1], m[2]]),
);
const locales = [...names.keys()].filter((code) => code !== "en");
const nameIn = (code) => {
  const name = new Intl.DisplayNames([code], { type: "language" }).of(code);
  // Georgian has no capital at the start of a word.
  return code === "ka" ? name : name.charAt(0).toLocaleUpperCase(code) + name.slice(1);
};
const file = (code) => (code === "en" ? "README.md" : `README.${code}.md`);

const MENU = /<!-- languages -->\n[\s\S]*?<!-- \/languages -->\n/;
const menu = (now) =>
  `<!-- languages -->\n<p align="center">\n${[...names.keys()]
    .map((code) =>
      code === now ? `  <strong>${nameIn(code)}</strong>` : `  <a href="${file(code)}">${nameIn(code)}</a>`,
    )
    .join(" ·\n")}\n</p>\n<!-- /languages -->\n`;

/** The top, then each section with its title. A "##" inside a command is not a title. */
function sections(text) {
  const out = [[]];
  let code = false;
  for (const line of text.split("\n")) {
    if (line.startsWith("```")) code = !code;
    if (!code && line.startsWith("## ")) out.push([]);
    out.at(-1).push(line);
  }
  return out.map((lines) => lines.join("\n").trim());
}
const mark = (text) => createHash("sha256").update(text).digest("hex").slice(0, 12);

/** Commands, drawings and addresses, put aside: [the text with numbers in their place, what was there]. */
function aside(text) {
  const kept = [];
  const keep = (v) => `⟦${kept.push(v) - 1}⟧`;
  const left = text
    .replace(/^```[\s\S]*?^```$/gm, keep)
    .replace(/(\]\()([^)\s]+)(\))/g, (_, a, url, b) => a + keep(url) + b)
    .replace(/((?:href|src|srcset|media)=")([^"]+)(")/g, (_, a, url, b) => a + keep(url) + b);
  return [left, kept];
}
/** What a translation must have in the same number: the numbers put aside, the tags, the words in code. */
const marks = (text) =>
  JSON.stringify((text.match(/⟦\d+⟧|<\/?[a-z]+|`[^`\n]+`|^#+ |^\|/gm) ?? []).map((m) => m.trim()).sort());

const args = process.argv.slice(2);
const checking = args[0] === "--check";
const asked = checking ? [] : args;
const unknown = asked.filter((code) => !locales.includes(code));
if (unknown.length > 0) {
  console.error(`Not a language of Bragnan: ${unknown.join(", ")}. It has: ${locales.join(", ")}.`);
  process.exit(1);
}

let english = readFileSync(join(ROOT, "README.md"), "utf8");
if (!MENU.test(english)) {
  console.error("README.md has lost its <!-- languages --> block.");
  process.exit(1);
}
const source = sections(english.replace(MENU, "<!-- languages -->\n"));

/** The sections a translation has, by the mark of their English. */
function known(code) {
  const path = join(ROOT, file(code));
  if (!existsSync(path)) return new Map();
  const text = readFileSync(path, "utf8").replace(MENU, "<!-- languages -->\n");
  const parts = text.split(/^<!-- from ([0-9a-f]{12}) -->\n/m).slice(1);
  return new Map(
    parts.flatMap((v, i) => (i % 2 ? [] : [[v, parts[i + 1].replace(/\n<\/div>\s*$/, "").trim()]])),
  );
}

if (checking) {
  let behind = 0;
  for (const code of locales) {
    const have = known(code);
    const old = source.filter((s) => !have.has(mark(s))).length;
    if (old === 0) continue;
    behind++;
    // Said, not refused: who corrects the English cannot always translate it.
    console.log(`::warning file=${file(code)}::${old} of ${source.length} sections are behind README.md`);
  }
  console.log(
    behind ? `${behind} translations are behind.` : "Every translation of the README is up to date.",
  );
  process.exit(0);
}

const dotenv = join(ROOT, ".env");
const key =
  process.env[KEY] ??
  (existsSync(dotenv) &&
    readFileSync(dotenv, "utf8")
      .match(new RegExp(`^${KEY}=(.*)$`, "m"))?.[1]
      ?.trim()
      .replace(/^["']|["']$/g, ""));
if (!key) {
  console.error(`Set ${KEY} (a key of https://openrouter.ai) in the environment or in .env.`);
  process.exit(1);
}

async function chat(system, user) {
  const res = await fetch("https://openrouter.ai/api/v1/chat/completions", {
    method: "POST",
    signal: AbortSignal.timeout(180_000),
    headers: { authorization: `Bearer ${key}`, "content-type": "application/json" },
    body: JSON.stringify({
      model: MODEL,
      temperature: 0,
      messages: [
        { role: "system", content: system },
        { role: "user", content: user },
      ],
    }),
  });
  if (!res.ok) throw new Error(`OpenRouter answered ${res.status}`);
  return (await res.json()).choices[0].message.content.trim();
}

async function translated(code, text) {
  const [left, kept] = aside(text);
  const rules =
    `${WORDING[code]} Keep the Markdown and the HTML as they are, with every line break of a table. Each number ` +
    "between ⟦ and ⟧ stands for something that is not translated: keep every one, where it belongs in the sentence. " +
    "Keep what is between backticks and the names of products as they are; Bragnan keeps its Latin letters.";
  for (let attempt = 1; ; attempt++) {
    const first = await chat(
      `You translate the README of an open-source project from English to ${names.get(code)}. Write what a native ` +
        `speaker who knows the subject would write, not word for word. ${rules} Answer with the translation alone.`,
      left,
    );
    const second = await chat(
      `You proofread the ${names.get(code)} translation of the README of an open-source project. Correct what says ` +
        "something else than the English, what is missing, and what a native speaker would not write. " +
        `${rules} Answer with the final translation alone.`,
      `ENGLISH\n\n${left}\n\nTRANSLATION\n\n${first}`,
    );
    const good = [second, first].find((t) => marks(t) === marks(left));
    if (good) return good.replace(/⟦(\d+)⟧/g, (_, n) => kept[Number(n)]);
    if (attempt === 4) throw new Error(`${code}: a section keeps losing its links or its code`);
  }
}

english = english.replace(MENU, menu("en"));
writeFileSync(join(ROOT, "README.md"), english);
const failed = [];
for (const code of asked.length > 0 ? asked : locales) {
  try {
    const have = known(code);
    const parts = await Promise.all(
      source.map(async (s) => [mark(s), have.get(mark(s)) ?? (await translated(code, s))]),
    );
    const body = parts.map(([m, text]) => `<!-- from ${m} -->\n${text}`).join("\n\n");
    // Read from right to left, commands aside.
    const whole = code === "ar" ? `<div dir="rtl">\n\n${body}\n\n</div>` : body;
    writeFileSync(join(ROOT, file(code)), `${whole.replace("<!-- languages -->\n", menu(code))}\n`);
    console.log(`${file(code)}: ${source.filter((s) => !have.has(mark(s))).length} sections translated`);
  } catch (e) {
    failed.push(code);
    console.error(`${file(code)}: ${e.message}`);
  }
}
process.exit(failed.length > 0 ? 1 : 0);
