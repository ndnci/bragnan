// cspell:ignore Écris ouvre
// What the widgets are given, what their links may begin, and their words: a phone shows a key instead of a text that
// is missing, and nothing else would say it before.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { test } from "node:test";
import { lookOf, startOf } from "../src/glance/look.ts";

const require = createRequire(import.meta.url);
const { androidStrings, appleStrings } = require("../plugins/glance-texts.js");
const at = (path) => new URL(path, import.meta.url);
const read = (path) => readFileSync(at(path), "utf8");
const messages = "../../../packages/i18n/messages/mobile/";
const catalogs = readdirSync(at(messages)).map((f) => [
  f.replace(".json", ""),
  JSON.parse(read(messages + f)),
]);
const english = JSON.parse(read(`${messages}en.json`));
const swift = (target) =>
  readdirSync(at(`../targets/${target}`))
    .filter((f) => f.endsWith(".swift"))
    .map((f) => read(`../targets/${target}/${f}`))
    .join("\n");

const now = new Date("2026-12-26T09:00:00Z");
const tasks = [
  { title: "Call the plumber", due_at: "2026-12-26T17:00:00Z" },
  { title: "Someday", due_at: null },
];

test("a widget is given numbers, and titles only when the person wants them", () => {
  const plain = lookOf(2, tasks, false, now);
  assert.deepEqual(plain, { at: 1798275600, waiting: 2, tasks: [{ due: 1798304400, title: null }] });
  assert.ok(!JSON.stringify(plain).includes("plumber"));
  assert.equal(lookOf(2, tasks, true, now).tasks[0].title, "Call the plumber");
  assert.equal(
    lookOf(0, [{ title: "a".repeat(500), due_at: now.toISOString() }], true, now).tasks[0].title.length,
    120,
  );
});

test("only a widget of this phone begins something", () => {
  assert.equal(startOf("talk", "k1", "k1"), "talk");
  assert.equal(startOf("talk", "k2", "k1"), null);
  assert.equal(startOf("talk", undefined, "k1"), null);
  assert.equal(startOf("talk", undefined, undefined), null);
  assert.equal(startOf("talk", "", ""), null);
  assert.equal(startOf("send", "k1", "k1"), null);
});

test("their texts are written as each phone reads them", () => {
  const texts = { askAbout: `Écris, l'app "s'ouvre" & va`, seen: "À {time}" };
  assert.match(androidStrings(texts), /name="glance_ask_about">Écris, l\\'app \\"s\\'ouvre\\" &amp; va</);
  assert.match(androidStrings(texts), /name="glance_seen">À %1\$s</);
  assert.match(appleStrings(texts), /"askAbout" = "Écris, l'app \\"s'ouvre\\" & va";/);
  assert.match(appleStrings(texts), /"seen %@" = "À %@";/);
});

test("the module has the English of the catalog", () => {
  const own = read("../modules/glance/android/src/main/res/values/strings.xml");
  assert.equal(own.slice(own.indexOf("<resources>")), androidStrings(english.glance));
});

test("every text of the iPhone and of the watch is in the catalog, and used", () => {
  for (const [target, part] of [
    ["widgets", "glance"],
    ["watch", "watch"],
  ]) {
    const code = swift(target);
    const missing = Object.keys(english[part]).filter((key) => !new RegExp(`"${key}( \\\\\\(|")`).test(code));
    assert.deepEqual(missing, [], target);
    // A key where a text is shown.
    const shown = [
      ...code.matchAll(
        /(?:Text|Label|Button|\.description|configurationDisplayName)\((?:[\w.]+ \? )?"(\w+)(?:"| \\\()/g,
      ),
    ];
    assert.ok(shown.length > 5, target);
    for (const [, key] of shown) assert.ok(key in english[part], `${target}: ${key}`);
  }
});

test("every language has them all, with what is put in them", () => {
  for (const [language, said] of catalogs)
    for (const part of ["glance", "watch"]) {
      assert.deepEqual(Object.keys(said[part] ?? {}), Object.keys(english[part]), `${language}: ${part}`);
      if (part === "glance") assert.match(said.glance.seen, /\{time\}/, language);
    }
});
