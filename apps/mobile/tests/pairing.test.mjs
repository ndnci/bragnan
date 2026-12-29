// Anybody can make a bragnan://pair link: one that opens the app is asked first, or a page could tie the
// phone to a server of its own, which would then receive what the person writes.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

const text = readFileSync(join(import.meta.dirname, "..", "app", "connect.tsx"), "utf8");
const between = (from, to) => {
  const start = text.indexOf(from);
  assert.ok(start >= 0, `${from} is not in connect.tsx any more`);
  return text.slice(start, text.indexOf(to, start));
};

test("a link that opened the app sends no code before the person accepts", () => {
  const opened = between("if (!params.link) return;", "[params.link]");
  assert.match(opened, /check\(l\.url, l\.code, l\.fingerprint\)/);
  assert.doesNotMatch(opened, /fromLink|pairFromLink|redeem/);
  assert.doesNotMatch(between("const check = async", "const confirm = async"), /redeem|pairFromLink/);
});

test("they see the address it leads to, and a button of its own", () => {
  const card = between("{found && (", "</Card>");
  assert.match(card, /\{found\.url\}/);
  assert.match(card, /"linkBody"/);
  assert.match(card, /onPress=\{\(\) => void confirm\(\)\}/);
});
