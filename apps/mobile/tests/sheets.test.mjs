// What comes up from the bottom is three quarters of the screen at most: past that, its content is reached with the finger.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

const root = join(import.meta.dirname, "..");

/** A sheet with the components of its own file that it shows. */
const whole = (sheet, text) =>
  [...sheet.matchAll(/<([A-Z]\w*)/g)].reduce(
    (seen, [, name]) => seen + (text.match(new RegExp(`function ${name}\\b[^]*?\\n}\\n`))?.[0] ?? ""),
    sheet,
  );

test("every sheet scrolls, or holds a list that does", () => {
  const cut = ["app", "src"].flatMap((dir) =>
    readdirSync(join(root, dir), { recursive: true })
      .filter((file) => file.endsWith(".tsx"))
      .filter((file) => {
        const text = readFileSync(join(root, dir, file), "utf8");
        const sheets = text.match(/<Sheet\b[^]*?<\/Sheet>/g) ?? [];
        const lists = /<ScrollView\b/.test(text);
        return sheets.some(
          (s) => !/^<Sheet\s[^]*?\bscrolls\b/.test(s) && !lists && !/<PickList\b/.test(whole(s, text)),
        );
      }),
  );
  assert.deepEqual(cut, []);
});
